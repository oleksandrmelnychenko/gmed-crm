import { useMemo, useState } from "react";
import { CalendarDays, ChevronLeft, ChevronRight, Pause, Play } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { appDateTimeFormat, formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { localizeTaskTitle } from "@/lib/task-labels";
import { conciergeTaskInterval, type ConciergeTask, type ConciergeTaskStatus } from "./model";
import { addTaskCalendarDays, isSameTaskCalendarDay, orderedTaskHierarchy, taskCalendarDays, taskTimelineColumns, taskTimelineSpan } from "./task-calendar";

const copy = {
  ru: { today: "Сегодня", previous: "Предыдущая неделя", next: "Следующая неделя", start: "Начало", end: "Окончание", unplanned: "Без дат", open: "Открыто", in_progress: "В работе", on_hold: "На паузе", review: "На проверке", completed: "Выполнено", cancelled: "Отменено", pause: "На паузу", resume: "Продолжить", launch: "Начать", outside: "Вне этой недели", task: "Задача", running: "продолжается", sinceCreated: "с момента создания" },
  de: { today: "Heute", previous: "Vorherige Woche", next: "Nächste Woche", start: "Beginn", end: "Ende", unplanned: "Ohne Datum", open: "Offen", in_progress: "In Arbeit", on_hold: "Pausiert", review: "Zur Prüfung", completed: "Erledigt", cancelled: "Storniert", pause: "Pausieren", resume: "Fortsetzen", launch: "Starten", outside: "Außerhalb dieser Woche", task: "Aufgabe", running: "läuft weiter", sinceCreated: "seit Anlage" },
};

export function TaskTimeline({ tasks, lang, now, onOpen, onStatusChange, availableStatusesForTask, updatingTaskId }: {
  tasks: ConciergeTask[];
  lang: Lang;
  now: Date;
  onOpen: (task: ConciergeTask) => void;
  onStatusChange: (task: ConciergeTask, status: string) => void;
  availableStatusesForTask: (task: ConciergeTask) => ConciergeTaskStatus[];
  updatingTaskId: string | null;
}) {
  const [focus, setFocus] = useState(now);
  const days = useMemo(() => taskCalendarDays("week", focus), [focus]);
  const rows = useMemo(() => orderedTaskHierarchy(tasks), [tasks]);
  const labels = copy[lang];
  const locale = lang === "ru" ? "ru-RU" : "de-DE";
  const format = (date: Date | null) => date ? formatAppDateTime(date) : "—";
  return (
    <section className="min-w-0 overflow-hidden rounded-lg bg-card" aria-label={lang === "ru" ? "Таймлайн задач" : "Aufgabenzeitplan"}>
      <div className="flex flex-wrap items-center justify-between gap-2 border-b px-3 py-2">
        <div className="flex items-center gap-1">
          <Button size="icon-sm" variant="ghost" className="pointer-coarse:size-11" aria-label={labels.previous} onClick={() => setFocus(addTaskCalendarDays(focus, -7))}><ChevronLeft /></Button>
          <Button size="sm" variant="outline" onClick={() => setFocus(now)}>{labels.today}</Button>
          <Button size="icon-sm" variant="ghost" className="pointer-coarse:size-11" aria-label={labels.next} onClick={() => setFocus(addTaskCalendarDays(focus, 7))}><ChevronRight /></Button>
        </div>
        <span className="text-sm font-medium">{`${formatAppDate(days[0])} – ${formatAppDate(days[6])}`}</span>
      </div>
      <div className="overflow-x-auto overscroll-x-contain [-webkit-overflow-scrolling:touch]">
        <div className="min-w-[980px]">
          <div className="grid grid-cols-[150px_minmax(0,1fr)] border-b bg-muted/30 text-xs sm:grid-cols-[230px_minmax(0,1fr)] lg:grid-cols-[360px_minmax(0,1fr)]">
            <div className="sticky left-0 z-10 w-[150px] bg-background px-3 py-2 font-medium shadow-[1px_0_0_var(--border)] sm:w-[230px] lg:w-[360px]">{labels.task} · {labels.start} — {labels.end}</div>
            <div className="grid grid-cols-7">{days.map((day) => <div key={day.toISOString()} className={cn("border-l px-2 py-2 text-center", isSameTaskCalendarDay(day, now) && "bg-accent font-semibold text-accent-foreground")}>
              {appDateTimeFormat(locale, { weekday: "short", day: "2-digit", month: "2-digit" }).format(day)}
            </div>)}</div>
          </div>
          {rows.map(({ task, depth }) => {
            const { start, end } = conciergeTaskInterval(task);
            const statusLabel = task.archived_at ? (lang === "ru" ? "В архиве" : "Archiviert") : labels[task.status];
            // The bar runs from the planned start (or creation) to the deadline,
            // completion, or today while the task is still open.
            const span = taskTimelineSpan(task, now);
            const columns = span ? taskTimelineColumns(span, days) : null;
            const target = task.status === "in_progress" ? "on_hold" : "in_progress";
            const actionable = !task.archived_at && ["open", "in_progress", "on_hold"].includes(task.status) && availableStatusesForTask(task).includes(target);
            return <div key={task.id} data-testid={`timeline-row-${task.id}`} className="grid grid-cols-[150px_minmax(0,1fr)] border-b last:border-0 sm:grid-cols-[230px_minmax(0,1fr)] lg:grid-cols-[360px_minmax(0,1fr)]">
              <div className="sticky left-0 z-10 flex w-[150px] items-start gap-2 bg-background px-3 py-2 shadow-[1px_0_0_var(--border)] sm:w-[230px] lg:w-[360px]" style={{ paddingLeft: 12 + Math.min(depth, 5) * 16 }}>
                <button className="min-w-0 flex-1 text-left" onClick={() => onOpen(task)}>
                  <span className="block break-words text-sm font-medium">{depth ? "↳ " : ""}{task.kind === "event" ? <CalendarDays className="mr-1 inline size-3.5" /> : null}{localizeTaskTitle(task.title, lang)}</span>
                  <span className="mt-1 block text-xs text-muted-foreground">{labels.start}: {format(start)}<br />{labels.end}: {format(end)}</span>
                  <span className="mt-1 block text-xs text-muted-foreground">{task.assigned_to_name}</span>
                  <Badge variant="outline" className={cn("mt-1 text-[10px]", task.status === "on_hold" && "border-amber-300 text-amber-700")}>{statusLabel}</Badge>
                </button>
                {actionable ? <Button size="icon-sm" variant={task.status === "in_progress" ? "outline" : "default"} disabled={updatingTaskId === task.id} aria-label={task.status === "in_progress" ? labels.pause : task.status === "on_hold" ? labels.resume : labels.launch} onClick={() => onStatusChange(task, target)}>{task.status === "in_progress" ? <Pause /> : <Play />}</Button> : null}
              </div>
              <div className="relative grid grid-cols-7 items-center">
                <div className="pointer-events-none absolute inset-0 grid grid-cols-7">{days.map((day) => <div key={day.toISOString()} className={cn("border-l", isSameTaskCalendarDay(day, now) && "bg-accent/40")} />)}</div>
                {span && columns ? <button onClick={() => onOpen(task)} title={`${task.title}: ${format(span.start)} — ${span.running ? labels.running : format(span.end)}`} className={cn("relative mx-1 flex items-center gap-1 rounded-md border px-2 py-1.5 text-left text-xs font-medium", columns.continuesBefore && "ml-0 rounded-l-none border-l-0", columns.continuesAfter && "mr-0 rounded-r-none border-r-0", task.archived_at ? "border-border bg-muted text-muted-foreground" : task.status === "on_hold" ? "border-dashed border-amber-400 bg-amber-50 text-amber-800" : task.status === "completed" ? "border-emerald-200 bg-emerald-50 text-emerald-800" : task.status === "cancelled" ? "border-border bg-muted text-muted-foreground line-through" : span.running && task.status !== "in_progress" ? "border-red-200 bg-red-50 text-red-800" : "border-orange-200 bg-orange-100 text-orange-900")} style={{ gridColumn: `${columns.from + 1} / ${columns.to + 2}` }}>{columns.continuesBefore ? <ChevronLeft className="size-3 shrink-0 opacity-60" aria-hidden /> : null}<span className="block min-w-0 truncate">{statusLabel}{span.impliedStart ? ` · ${labels.sinceCreated}` : ""}{span.running ? ` · ${labels.running}` : ""}</span>{columns.continuesAfter || span.running ? <ChevronRight className="size-3 shrink-0 opacity-60" aria-hidden /> : null}</button> : <span className="relative col-span-7 px-3 text-center text-xs text-muted-foreground">{span ? labels.outside : labels.unplanned}</span>}
              </div>
            </div>;
          })}
        </div>
      </div>
    </section>
  );
}
