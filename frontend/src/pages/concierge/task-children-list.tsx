import { CalendarDays, Check, GitBranch, LoaderCircle } from "lucide-react";
import type { ReactNode } from "react";

import { SectionHeading } from "@/components/ui/section-heading";
import { Badge } from "@/components/ui/badge";
import { formatAppDateTime } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { localizeTaskTitle } from "@/lib/task-labels";
import { cn } from "@/lib/utils";

import { isConciergeTaskOverdue, type ConciergeTask } from "./model";
import { subtaskTickPath } from "./subtask-flow";
import { subtaskProgress } from "./task-workflow";

const copy = {
  de: {
    title: "Unteraufgaben und Termine", empty: "Noch keine Unteraufgaben oder Termine.", event: "Termin", overdue: "Überfällig", done: "Als erledigt markieren",
    statuses: { open: "Offen", in_progress: "In Arbeit", on_hold: "Pausiert", review: "Zur Prüfung", completed: "Erledigt", cancelled: "Storniert" },
  },
  ru: {
    title: "Подзадачи и события", empty: "Подзадач и событий пока нет.", event: "Событие", overdue: "Просрочено", done: "Отметить выполненной",
    statuses: { open: "Открыто", in_progress: "В работе", on_hold: "На паузе", review: "На проверке", completed: "Выполнено", cancelled: "Отменено" },
  },
} as const;

/** The subtasks of a card as a plain list: tick one off, or open it. */
export function TaskChildrenList({ rows, lang, userId, userRole, disabled, tickingId, actions, onTick, onOpen }: {
  rows: ConciergeTask[];
  lang: Lang;
  userId: string | null | undefined;
  userRole: string | null | undefined;
  disabled: boolean;
  tickingId: string | null;
  actions?: ReactNode;
  onTick: (task: ConciergeTask) => void;
  onOpen?: (task: ConciergeTask) => void;
}) {
  const labels = copy[lang];
  const progress = subtaskProgress(rows);
  const now = new Date();
  // The order they were added in: a tick must not move a row.
  const ordered = [...rows].sort((a, b) => a.created_at.localeCompare(b.created_at) || a.id.localeCompare(b.id));
  return (
    <section data-testid="task-children-list" aria-label={labels.title} className="overflow-hidden rounded-lg bg-card">
      <div className={cn("flex min-w-0 flex-wrap items-center justify-between gap-x-3 gap-y-1 px-3 py-2", rows.length > 0 && "border-b border-border/60")}>
        <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
          <h3><SectionHeading icon={GitBranch}>{labels.title}</SectionHeading></h3>
          {rows.length === 0 ? <span className="text-xs text-muted-foreground">{labels.empty}</span>
            : progress.total > 0 ? <Badge variant="secondary" className="rounded-full tabular-nums">{progress.done}/{progress.total}</Badge> : null}
        </div>
        {actions ? <div className="flex flex-wrap items-center gap-2">{actions}</div> : null}
      </div>
      {rows.length > 0 ? (
        <ul className="divide-y divide-border/60">
          {ordered.map((task) => {
            const title = localizeTaskTitle(task.title, lang);
            const ticked = task.status === "completed" || task.status === "review";
            const closed = task.status === "completed" || task.status === "cancelled";
            const end = task.kind === "event" ? task.starts_at ?? task.ends_at : task.due_at ?? task.starts_at;
            const overdue = !task.archived_at && isConciergeTaskOverdue(task, now);
            const canTick = !task.archived_at && subtaskTickPath(task, userId, userRole) !== null;
            return (
              <li key={task.id} className="flex min-w-0 items-center gap-1 px-1.5 py-1">
                <button
                  type="button"
                  role="checkbox"
                  aria-checked={ticked}
                  aria-label={`${labels.done}: ${title}`}
                  title={labels.done}
                  disabled={disabled || !canTick}
                  className="flex size-10 shrink-0 items-center justify-center rounded-md outline-none focus-visible:ring-[3px] focus-visible:ring-ring/30 disabled:opacity-60 pointer-coarse:size-12"
                  onClick={() => onTick(task)}
                >
                  {tickingId === task.id ? <LoaderCircle className="size-4 animate-spin text-muted-foreground" /> : (
                    <span className={cn("flex size-5 items-center justify-center rounded border border-input bg-field", ticked && "border-primary bg-primary text-primary-foreground")}>
                      {ticked ? <Check className="size-3.5" /> : null}
                    </span>
                  )}
                </button>
                <button
                  type="button"
                  className="min-w-0 flex-1 rounded-md px-1 py-1.5 text-left outline-none hover:bg-muted/40 focus-visible:ring-[3px] focus-visible:ring-ring/30 disabled:cursor-default"
                  disabled={disabled || !onOpen}
                  onClick={() => onOpen?.(task)}
                >
                  <span className={cn("block break-words text-sm font-medium", closed && "text-muted-foreground line-through")}>{title}</span>
                  <span className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
                    {task.kind === "event" ? <span className="flex items-center gap-1"><CalendarDays className="size-3" />{labels.event}</span> : null}
                    {end ? <time dateTime={end}>{formatAppDateTime(new Date(end))}</time> : null}
                    {task.assigned_to_name && task.assigned_to !== userId ? <span>{task.assigned_to_name}</span> : null}
                    {overdue ? <span className="font-medium text-destructive">{labels.overdue}</span> : null}
                  </span>
                </button>
                {task.status === "open" || task.status === "completed" ? null : <Badge variant="outline" className="mr-1.5 shrink-0">{labels.statuses[task.status]}</Badge>}
              </li>
            );
          })}
        </ul>
      ) : null}
    </section>
  );
}
