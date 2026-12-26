import type { ReactNode } from "react";
import {
  Archive,
  ArchiveRestore,
  ArrowUpRight,
  Building2,
  Clock3,
  FolderKanban,
  ListChecks,
  MessageSquareText,
  Pencil,
  ReceiptText,
  Trash2,
  Truck,
  UserRound,
  UsersRound,
  Workflow,
} from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { OverflowMenu, type OverflowMenuItem } from "@/components/ui/overflow-menu";
import { StatusChip } from "@/components/ui/status-chip";
import type { Lang } from "@/lib/i18n";
import { localizeTaskTitle } from "@/lib/task-labels";
import { cn } from "@/lib/utils";

import type { ConciergeTask, ConciergeTaskStatus } from "./model";
import { nextTaskStatus, taskStatusIcons, taskTimeLine } from "./task-board-model";
import { conciergeTaskStatusLabel } from "./task-history";
import type { TaskWorkflowCount } from "./task-workflow";

const copy = {
  de: {
    actions: "Aktionen",
    event: "Termin",
    low: "Niedrige Priorität",
    high: "Hohe Priorität",
    urgent: "Dringend",
    external: "Extern",
    archived: "Archiviert",
    edit: "Bearbeiten",
    delete: "Löschen",
    archive: "Archivieren",
    restore: "Wiederherstellen",
    receipt: "Beleg",
    addReceipt: "Beleg hinzufügen",
    subtasks: "Unteraufgaben",
    subtasksDone: (done: number, total: number) => `Unteraufgaben: ${done} von ${total} erledigt`,
    checklist: (done: number, total: number) => `Checkliste: ${done} von ${total}`,
    comments: (count: number) => `Kommentare: ${count}`,
    parent: "Gehört zu",
    accountOff: "Konto deaktiviert",
    start: "Starten",
    resume: "Fortsetzen",
    move: {
      open: "Wieder öffnen",
      in_progress: "In Arbeit nehmen",
      on_hold: "Pausieren",
      review: "Zur Prüfung geben",
      completed: "Erledigen",
      cancelled: "Stornieren",
    },
  },
  ru: {
    actions: "Действия",
    event: "Событие",
    low: "Низкий приоритет",
    high: "Высокий приоритет",
    urgent: "Срочно",
    external: "Внешняя",
    archived: "В архиве",
    edit: "Изменить",
    delete: "Удалить",
    archive: "В архив",
    restore: "Восстановить",
    receipt: "Чек",
    addReceipt: "Добавить чек",
    subtasks: "Подзадачи",
    subtasksDone: (done: number, total: number) => `Подзадачи: выполнено ${done} из ${total}`,
    checklist: (done: number, total: number) => `Чек-лист: ${done} из ${total}`,
    comments: (count: number) => `Комментарии: ${count}`,
    parent: "В составе",
    accountOff: "аккаунт отключён",
    start: "Начать",
    resume: "Продолжить",
    move: {
      open: "Вернуть в открытые",
      in_progress: "Взять в работу",
      on_hold: "На паузу",
      review: "На проверку",
      completed: "Завершить",
      cancelled: "Отменить",
    },
  },
} as const;

function priorityTone(priority: string) {
  if (priority === "urgent") return "border-rose-200 bg-rose-50 text-rose-700";
  if (priority === "high") return "border-orange-200 bg-orange-50 text-orange-700";
  return "border-slate-200 bg-slate-50 text-slate-600";
}

function Fact({ icon: Icon, children, className }: { icon: typeof Clock3; children: ReactNode; className?: string }) {
  return (
    <span className={cn("flex min-w-0 items-center gap-1.5", className)}>
      <Icon aria-hidden="true" className="size-3.5 shrink-0" />
      <span className="min-w-0 truncate">{children}</span>
    </span>
  );
}

export function TaskCard({
  task,
  parentTask,
  subCount,
  lang,
  now,
  row = false,
  showAssignee,
  receiptButton,
  busy,
  canModify,
  canDelete,
  canChangeStatus,
  canAddExpense,
  availableStatuses,
  onOpen,
  onEdit,
  onDelete,
  onArchive,
  onRestore,
  onExpense,
  onStatusChange,
  onWorkflow,
}: {
  task: ConciergeTask;
  parentTask?: ConciergeTask;
  subCount?: TaskWorkflowCount;
  lang: Lang;
  now: Date;
  /** A line of the list instead of a card of the board. */
  row?: boolean;
  /** The reader does not need his own name on each of his tasks. */
  showAssignee: boolean;
  /** Receipts are part of the reader's daily work: a button, not a menu entry. */
  receiptButton: boolean;
  busy: boolean;
  canModify: boolean;
  canDelete: boolean;
  canChangeStatus: boolean;
  canAddExpense: boolean;
  availableStatuses: ConciergeTaskStatus[];
  onOpen: (task: ConciergeTask) => void;
  onEdit: (task: ConciergeTask) => void;
  onDelete: (task: ConciergeTask) => void;
  onArchive: (task: ConciergeTask) => void;
  onRestore: (task: ConciergeTask) => void;
  onExpense: (task: ConciergeTask) => void;
  onStatusChange: (task: ConciergeTask, status: string) => void;
  onWorkflow: (task: ConciergeTask) => void;
}) {
  const labels = copy[lang];
  const archived = Boolean(task.archived_at);
  const terminal = task.status === "completed" || task.status === "cancelled";
  const assigneeGone = task.assigned_to_active === false && !terminal && !archived;
  const time = taskTimeLine(task, now, lang);
  const movable = !archived && canChangeStatus;
  const next = movable ? nextTaskStatus(task, availableStatuses) : null;
  const nextLabel = next === "in_progress"
    ? task.status === "on_hold" ? labels.resume : labels.start
    : next ? labels.move[next] : "";
  const NextIcon = next ? taskStatusIcons[next] : null;
  const showReceipt = !archived && canAddExpense;

  const items: OverflowMenuItem[] = [];
  if (!archived && canModify) {
    items.push({ key: "edit", label: labels.edit, icon: <Pencil />, disabled: busy, onSelect: () => onEdit(task) });
  }
  if (movable) {
    for (const status of availableStatuses) {
      if (status === task.status || status === next) continue;
      const Icon = taskStatusIcons[status];
      items.push({ key: status, label: labels.move[status], icon: <Icon />, disabled: busy, onSelect: () => onStatusChange(task, status) });
    }
  }
  if (showReceipt && !receiptButton) {
    items.push({ key: "receipt", label: labels.addReceipt, icon: <ReceiptText />, disabled: busy, onSelect: () => onExpense(task) });
  }
  if (!subCount?.total) {
    items.push({ key: "workflow", label: labels.subtasks, icon: <Workflow />, onSelect: () => onWorkflow(task) });
  }
  if (canModify && archived) {
    items.push({ key: "restore", label: labels.restore, icon: <ArchiveRestore />, disabled: busy, onSelect: () => onRestore(task) });
  }
  const archivable = canModify && terminal && !archived;
  if (!archived && canDelete) {
    items.push({ key: "delete", label: labels.delete, icon: <Trash2 />, disabled: busy, className: "text-destructive [&_svg]:text-destructive", onSelect: () => onDelete(task) });
  }

  const badges = [
    task.priority === "low" || task.priority === "high" || task.priority === "urgent" ? (
      <Badge key="priority" variant="outline" className={cn("rounded-full text-[10px]", priorityTone(task.priority))}>{labels[task.priority]}</Badge>
    ) : null,
    task.kind === "event" ? (
      <Badge key="event" variant="outline" className="rounded-full border-violet-200 bg-violet-50 text-[10px] text-violet-700">{labels.event}</Badge>
    ) : null,
    task.task_audience === "external" && !task.external_assignee_name ? (
      <Badge key="external" variant="outline" className="rounded-full text-[10px]">{labels.external}</Badge>
    ) : null,
    archived ? <Badge key="archived" variant="outline" className="rounded-full text-[10px]">{labels.archived}</Badge> : null,
    row ? <StatusChip key="status" tone="neutral">{conciergeTaskStatusLabel(task.status, lang)}</StatusChip> : null,
  ].filter(Boolean);

  const menu = <OverflowMenu label={labels.actions} items={items} triggerClassName="border-transparent bg-transparent sm:w-8 sm:px-0" />;

  return (
    <article
      tabIndex={-1}
      data-task-card-id={task.id}
      data-testid={`task-card-${task.id}`}
      className={cn(
        "relative min-w-0 max-w-full rounded-lg border border-foreground/15 bg-card p-3 transition-colors duration-150 hover:border-foreground/30 focus:outline-2 focus:outline-offset-2 focus:outline-primary",
        row && "sm:flex sm:items-center sm:gap-4",
      )}
    >
      <div className="min-w-0 flex-1">
        <div className="flex items-start gap-1">
          <button type="button" className="min-w-0 flex-1 text-left" onClick={() => onOpen(task)}>
            {badges.length ? <span className="mb-1.5 flex flex-wrap items-center gap-1.5">{badges}</span> : null}
            <h3 className="break-words text-sm font-semibold leading-snug text-foreground [overflow-wrap:anywhere]">{localizeTaskTitle(task.title, lang)}</h3>
            <span className={cn("mt-2 text-xs text-muted-foreground", row ? "flex flex-wrap gap-x-4 gap-y-1" : "grid gap-1")}>
              <span className={cn("flex min-w-0 items-start gap-1.5 tabular-nums", time.overdue && "font-medium text-rose-700 dark:text-rose-300")}>
                <Clock3 aria-hidden="true" className="mt-px size-3.5 shrink-0" />
                <span className="min-w-0" data-testid="task-time">{time.text}</span>
              </span>
              {task.patient_name ? <Fact icon={UserRound} className="text-foreground">{task.patient_name}</Fact> : null}
              {showAssignee ? (
                <Fact icon={UsersRound} className={cn(assigneeGone && "text-rose-700 dark:text-rose-300")}>
                  {task.assigned_to_name}{assigneeGone ? <span data-testid="task-assignee-deactivated"> · {labels.accountOff}</span> : null}
                </Fact>
              ) : null}
              {task.task_audience === "external" && task.external_assignee_name ? <Fact icon={Truck}>{task.external_assignee_name}</Fact> : null}
              {task.provider_name ? <Fact icon={Building2}>{task.provider_name}</Fact> : null}
              {task.project_name ? <Fact icon={FolderKanban}>{task.project_name}</Fact> : null}
              {task.checklist_total ? <Fact icon={ListChecks}>{labels.checklist(task.checklist_completed ?? 0, task.checklist_total)}</Fact> : null}
              {task.comment_count ? <Fact icon={MessageSquareText}>{labels.comments(task.comment_count)}</Fact> : null}
            </span>
          </button>
          {row ? null : <div className="-mr-1.5 -mt-1.5">{menu}</div>}
        </div>
        {subCount?.total ? (
          <button
            type="button"
            data-workflow-task-id={task.id}
            className="mt-1.5 flex min-h-7 max-w-full items-center gap-1.5 rounded-md text-left text-xs text-primary hover:underline"
            onClick={() => onWorkflow(task)}
          >
            <Workflow className="size-3.5 shrink-0" />
            <span data-testid={`task-sub-count-${task.id}`} className="truncate">{labels.subtasksDone(subCount.done, subCount.active)}</span>
          </button>
        ) : null}
        {parentTask ? (
          <button
            type="button"
            className="mt-1.5 flex min-h-7 w-full min-w-0 items-center gap-1.5 rounded-md text-left text-xs text-primary hover:underline"
            onClick={() => onWorkflow(parentTask)}
          >
            <ArrowUpRight className="size-3.5 shrink-0" />
            <span className="truncate">{labels.parent}: {localizeTaskTitle(parentTask.title, lang)}</span>
          </button>
        ) : null}
      </div>
      {next || archivable || (showReceipt && receiptButton) || row ? (
        <div className={cn("mt-3 flex items-center gap-2", row && "sm:mt-0 sm:shrink-0")}>
          {next && NextIcon ? (
            <Button type="button" size="sm" variant="outline" className={cn("h-8 text-xs pointer-coarse:h-11", !row && "flex-1")} disabled={busy} onClick={() => onStatusChange(task, next)}>
              <NextIcon />{nextLabel}
            </Button>
          ) : null}
          {archivable ? (
            <Button type="button" size="sm" variant="outline" className={cn("h-8 text-xs pointer-coarse:h-11", !row && "flex-1")} disabled={busy} data-testid="task-archive" onClick={() => onArchive(task)}>
              <Archive />{labels.archive}
            </Button>
          ) : null}
          {showReceipt && receiptButton ? (
            <Button type="button" size="sm" variant="outline" className={cn("h-8 text-xs pointer-coarse:h-11", !row && "flex-1")} disabled={busy} onClick={() => onExpense(task)}>
              <ReceiptText />{labels.receipt}
            </Button>
          ) : null}
          {row ? <div className="ml-auto">{menu}</div> : null}
        </div>
      ) : null}
    </article>
  );
}
