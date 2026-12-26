import { SectionHeading } from "@/components/ui/section-heading";
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import {
  Link2,
  MessagesSquare,
  History,
  GitBranch,
  type LucideIcon,
  ArchiveRestore,
  ArrowLeft,
  Building2,
  Cake,
  Check,
  ChevronDown,
  Circle,
  CircleSlash,
  ClipboardList,
  ExternalLink,
  FolderKanban,
  ListChecks,
  LoaderCircle,
  MessageSquareText,
  Pencil,
  Plus,
  ReceiptText,
  Save,
  Trash2,
  UserRound,
  X,
} from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { SelectField } from "@/components/ui/select-field";
import { ApiRequestError, apiFetch, clearApiCache } from "@/lib/api";
import { formatAppDate, formatAppDateTime, isoToBerlinLocalInput } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import type { Lang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { useTaskRealtimeRefresh } from "./use-task-realtime";
import { cn } from "@/lib/utils";
import { localizeTaskNote, localizeTaskTitle } from "@/lib/task-labels";

import type {
  ConciergeTask,
  ConciergeTaskChecklistItem,
  ConciergeTaskComment,
  ConciergeTaskDetail,
} from "./model";
import {
  CONCIERGE_TASK_SERVICE_TYPES,
  availableConciergeTaskStatuses,
  conciergeTaskServiceTypeLabel,
  canAttachToConciergeTask,
  canChangeConciergeTaskStatus,
  canDeleteConciergeTask,
  canEditConciergeChecklistItem,
  canMarkConciergeTaskNotRequired,
  canModifyConciergeTask,
  conciergeTaskCode,
  conciergeTaskErrorMessage,
  conciergeTaskNotRequiredPath,
  isConciergeTaskOverdue,
} from "./model";
import {
  conciergeDialogContentClassName,
  ConciergeDialogBody,
  ConciergeDialogFooter,
  ConciergeDialogHeader,
} from "./dialog-layout";
import {
  ConciergeExpenseReceiptDialog,
  type ConciergeExpenseSubject,
} from "./concierge-expense-receipt-dialog";
import {
  downloadTaskExpenseReceipt,
  getTaskExpenseContext,
  getTaskExpenses,
  uploadTaskExpense,
} from "./expense-receipt-api";
import type {
  ConciergeExpenseContext,
  ConciergeExpenseItem,
  ConciergeExpenseMutationResponse,
  ConciergeExpenseSubmitInput,
} from "./expense-receipt-model";
import { conciergeExpenseSubmitErrorMessage, expenseDecisionReason, expenseHeading, expenseVatRate } from "./expense-receipt-model";
import { ConciergeTaskAttachments } from "./task-attachments";
import { ConciergeServiceBookingActionById } from "./provider-booking-dialog";
import { openSubtaskCount, subtaskProgress } from "./task-workflow";
import { closeOpenSubtasks, completableParentAfterChild, completeParentTask, needsOpenChecklistConfirmation, openChecklistCount, OpenChecklistCompletionDialog, ParentCloseChoiceDialog, skippedSubtasksNotice, subtaskCloseStatus, tickSubtask, ParentCompletionSuggestionDialog, type OpenChecklistRequest, type ParentCloseRequest, type ParentCompletionSuggestion } from "./subtask-flow";
import { conciergeTaskHistoryDetail, conciergeTaskHistoryEventLabel } from "./task-history";
import { billingSuggestionCopy } from "./billing-suggestion";
import { payerCopy } from "./payer-choice";
import { TaskChildrenList } from "./task-children-list";
import { TaskWorkLogDialog } from "./task-work-log-dialog";
import { taskWorkLogCopy } from "./task-work-log-fields";
import { TASK_WORK_LOG_DETAIL_KEYS, canRecordTaskWorkLog, formatSpentMinutes, formatWorkMoment, needsWorkReport, taskExpenseTotals } from "./task-work-log-model";

const copy = {
  de: {
    loading: "Aufgabe wird geladen",
    unavailable: "Die Aufgabe wurde gelöscht oder ist nicht mehr verfügbar.",
    children: "Unteraufgaben und Termine",
    vat: "MwSt.",
    correctExpense: "Beleg korrigieren",
    corrected: "Korrigiert",
    paidSelf: "Selbst bezahlt",
    paidByPerson: "Ausgelegt von",
    paidFromAdvance: "Aus GMED-Vorschuss",
    paidPatient: "Vom Patienten bezahlt",
    paidAgency: "Von GMED bezahlt",
    unpaid: "Noch nicht bezahlt",
    emptyChildren: "Noch keine Unteraufgaben oder Termine",
    childrenDone: "Erledigt",
    overdue: "Überfällig",
    noMatchingChildren: "Keine Unteraufgaben oder Termine entsprechen den Filtern.",
    subtask: "Unteraufgabe",
    event: "Termin",
    parentTask: "Zur übergeordneten Aufgabe",
    title: "Titel",
    type: "Typ",
    code: "ID",
    period: "Zeitraum",
    start: "Beginn",
    end: "Ende / Frist",
    noDate: "Ohne Termin",
    noAssignee: "Nicht zugewiesen",
    checklist: "Checkliste",
    addChecklist: "Checklistenpunkt hinzufügen",
    checklistPlaceholder: "Nächster Arbeitsschritt",
    comments: "Kommentare",
    addComment: "Kommentar hinzufügen",
    commentPlaceholder: "Operative Übergabe oder Rückmeldung",
    history: "Aktivitätsverlauf",
    emptyChecklist: "Noch keine Checklistenpunkte",
    emptyComments: "Noch keine Kommentare",
    emptyHistory: "Noch keine Aktivität",
    reminder: "Erinnerung",
    due: "Termin",
    assignee: "Zuständig",
    note: "Interner Kommentar",
    purchaseLimit: "Einkaufslimit",
    receiptsTotal: "Belege",
    overLimit: "über dem Limit",
    location: "Ort oder Adresse",
    status: "Status",
    priority: "Priorität",
    category: "Kategorie",
    internal: "Intern",
    external: "Extern",
    patient: "Patient / Kunde",
    provider: "Provider",
    project: "Projekt",
    order: "Auftrag",
    birthDate: "Geburtsdatum",
    externalAssignee: "Externer Ausführender",
    open: "Offen",
    in_progress: "In Arbeit",
    on_hold: "Pausiert",
    review: "Zur Prüfung",
    completed: "Erledigt",
    cancelled: "Storniert",
    low: "Niedrig",
    normal: "Normal",
    high: "Hoch",
    urgent: "Dringend",
    created: "Aufgabe angelegt",
    updated: "Aufgabe aktualisiert",
    status_changed: "Status geändert",
    reassigned: "Neu zugewiesen",
    reminder_changed: "Erinnerung geändert",
    reminder_sent: "Erinnerung gesendet",
    comment_added: "Kommentar hinzugefügt",
    checklist_item_added: "Checklistenpunkt hinzugefügt",
    checklist_item_toggled: "Checklistenpunkt aktualisiert",
    checklist_item_edited: "Checklistenpunkt bearbeitet",
    checklist_item_deleted: "Checklistenpunkt gelöscht",
    comment_edited: "Kommentar bearbeitet",
    comment_deleted: "Kommentar gelöscht",
    attachment_added: "Anhang hinzugefügt",
    attachment_deleted: "Anhang entfernt",
    expense_submitted: "Ausgabe erfasst",
    service: "Concierge-Service",
    openService: "Service öffnen",
    archived: "Aufgabe archiviert",
    archiveAction: "Archivieren",
    archivedStatus: "Archiviert",
    restoreAction: "Wiederherstellen",
    restored: "Aufgabe wiederhergestellt",
    delete: "Löschen",
    deleteTitle: "Aufgabe löschen?",
    deleteMessage: "Die Aufgabe verschwindet aus dem Aufgabenmanager.",
    notRequired: "Nicht erforderlich",
    notRequiredTitle: "Als nicht erforderlich markieren?",
    notRequiredMessage: "Die Aufgabe wird storniert und der Checklistenpunkt als „Nicht erforderlich“ geschlossen.",
    cancel: "Abbrechen",
    overview: "Aufgabendaten",
    links: "Verknüpfungen",
    expenses: "Ausgaben",
    addExpense: "Ausgabe erfassen",
    emptyExpenses: "Für diese Aufgabe wurden noch keine Ausgaben erfasst.",
    expenseLoadFailed: "Die Ausgaben dieser Aufgabe konnten nicht geladen werden.",
    pending_review: "Zur Prüfung",
    posted: "Bestätigt",
    rejected: "Abgelehnt",
    reversed: "Storniert",
    expenseReason: "Grund",
    noReceipt: "Kein Beleg",
    downloadReceipt: "Beleg herunterladen",
    edit: "Bearbeiten",
    save: "Speichern",
    edited: "Bearbeitet",
    confirmStatus: "OK",
    cancelStatus: "Änderung verwerfen",
    cancelEdit: "Bearbeitung abbrechen",
    deleteChecklistTitle: "Checklistenpunkt löschen?",
    deleteChecklistMessage: "Der Checklistenpunkt wird entfernt.",
    deleteCommentTitle: "Kommentar löschen?",
    deleteCommentMessage: "Der Kommentar wird entfernt.",
  },
  ru: {
    loading: "Загрузка задачи",
    unavailable: "Задача удалена или больше недоступна.",
    children: "Подзадачи и события",
    vat: "НДС",
    correctExpense: "Исправить чек",
    corrected: "Исправлен",
    paidSelf: "Оплатил сам",
    paidByPerson: "Оплатил сотрудник",
    paidFromAdvance: "Из выданных GMED",
    paidPatient: "Оплатил пациент",
    paidAgency: "Оплатил GMED",
    unpaid: "Ещё не оплачено",
    emptyChildren: "Подзадач и событий пока нет",
    childrenDone: "Выполнено",
    overdue: "Просрочено",
    noMatchingChildren: "Нет подзадач и событий, соответствующих фильтрам.",
    subtask: "Подзадача",
    event: "Событие",
    parentTask: "К основной задаче",
    title: "Название",
    type: "Тип",
    code: "ID",
    period: "Период",
    start: "Начало",
    end: "Окончание / срок",
    noDate: "Без срока",
    noAssignee: "Не назначен",
    checklist: "Чек-лист",
    addChecklist: "Добавить пункт",
    checklistPlaceholder: "Следующий операционный шаг",
    comments: "Комментарии",
    addComment: "Добавить комментарий",
    commentPlaceholder: "Результат, договорённость или передача смены",
    history: "История действий",
    emptyChecklist: "Пунктов чек-листа пока нет",
    emptyComments: "Комментариев пока нет",
    emptyHistory: "История пока пуста",
    reminder: "Напоминание",
    due: "Срок",
    assignee: "Исполнитель",
    note: "Внутренний комментарий",
    purchaseLimit: "Лимит на покупку",
    receiptsTotal: "Чеки",
    overLimit: "больше лимита",
    location: "Место или адрес",
    status: "Статус",
    priority: "Приоритет",
    category: "Категория",
    internal: "Внутренняя",
    external: "Внешняя",
    patient: "Пациент / клиент",
    provider: "Провайдер",
    project: "Проект",
    order: "Заказ",
    birthDate: "Дата рождения",
    externalAssignee: "Внешний исполнитель",
    open: "Открыто",
    in_progress: "В работе",
    on_hold: "На паузе",
    review: "На проверке",
    completed: "Выполнено",
    cancelled: "Отменено",
    low: "Низкий",
    normal: "Обычный",
    high: "Высокий",
    urgent: "Срочный",
    created: "Задача создана",
    updated: "Задача изменена",
    status_changed: "Статус изменён",
    reassigned: "Исполнитель изменён",
    reminder_changed: "Напоминание изменено",
    reminder_sent: "Напоминание отправлено",
    comment_added: "Добавлен комментарий",
    checklist_item_added: "Добавлен пункт чек-листа",
    checklist_item_toggled: "Пункт чек-листа изменён",
    checklist_item_edited: "Пункт чек-листа отредактирован",
    checklist_item_deleted: "Пункт чек-листа удалён",
    comment_edited: "Комментарий отредактирован",
    comment_deleted: "Комментарий удалён",
    attachment_added: "Файл прикреплён",
    attachment_deleted: "Файл удалён",
    expense_submitted: "Добавлен расход",
    service: "Консьерж-сервис",
    openService: "Открыть сервис",
    archived: "Задача перемещена в архив",
    archiveAction: "В архив",
    archivedStatus: "В архиве",
    restoreAction: "Восстановить",
    restored: "Задача восстановлена из архива",
    delete: "Удалить",
    deleteTitle: "Удалить задачу?",
    deleteMessage: "Задача исчезнет из менеджера задач.",
    notRequired: "Не требуется",
    notRequiredTitle: "Отметить как «Не требуется»?",
    notRequiredMessage: "Задача будет отменена, а пункт чек-листа закроется со статусом «Не требуется».",
    cancel: "Отмена",
    overview: "Данные задачи",
    links: "Связи",
    expenses: "Расходы",
    addExpense: "Добавить расход",
    emptyExpenses: "Для этой задачи ещё не добавляли расходы.",
    expenseLoadFailed: "Не удалось загрузить расходы этой задачи.",
    pending_review: "На проверке",
    posted: "Подтверждено",
    rejected: "Отклонено",
    reversed: "Сторнировано",
    expenseReason: "Причина",
    noReceipt: "Документа нет",
    downloadReceipt: "Скачать подтверждение",
    edit: "Изменить",
    save: "Сохранить",
    edited: "Изменено",
    confirmStatus: "ОК",
    cancelStatus: "Отменить изменение",
    cancelEdit: "Отменить редактирование",
    deleteChecklistTitle: "Удалить пункт чек-листа?",
    deleteChecklistMessage: "Пункт будет удалён.",
    deleteCommentTitle: "Удалить комментарий?",
    deleteCommentMessage: "Комментарий будет удалён.",
  },
} as const;

function dateTime(value: string | null) {
  if (!value) return "—";
  return formatAppDateTime(value) || "—";
}

function dateOnly(value: string | null) {
  if (!value) return "—";
  return formatAppDate(value) || value;
}

function expenseMoney(value: string, currency: string) {
  const amount = Number(value);
  if (!Number.isFinite(amount)) return `${value} ${currency}`;
  return formatMoneyAmount(amount, currency || "EUR");
}

function expenseStatusClassName(status: ConciergeExpenseItem["status"]) {
  if (status === "posted") return "border-emerald-200 bg-emerald-50 text-emerald-700";
  if (status === "rejected") return "border-rose-200 bg-rose-50 text-rose-700";
  if (status === "reversed") return "border-slate-200 bg-slate-50 text-slate-700";
  return "border-amber-200 bg-amber-50 text-amber-700";
}

function taskPriorityClassName(priority: string) {
  if (priority === "urgent") return "border-rose-200 bg-rose-50 text-rose-700";
  if (priority === "high") return "border-orange-200 bg-orange-50 text-orange-700";
  if (priority === "low") return "border-slate-200 bg-slate-50 text-slate-600";
  return "border-sky-200 bg-sky-50 text-sky-700";
}

function taskAudienceClassName(audience: string) {
  return audience === "external"
    ? "border-violet-200 bg-violet-50 text-violet-700"
    : "border-emerald-200 bg-emerald-50 text-emerald-700";
}

function taskStatusClassName(status: ConciergeTask["status"]) {
  switch (status) {
    case "open": return "border-orange-200 bg-orange-50 text-orange-700 dark:border-orange-500/30 dark:bg-orange-500/10 dark:text-orange-300";
    case "in_progress": return "border-sky-200 bg-sky-50 text-sky-700 dark:border-sky-500/30 dark:bg-sky-500/10 dark:text-sky-300";
    case "on_hold": return "border-amber-200 bg-amber-50 text-amber-700 dark:border-amber-500/30 dark:bg-amber-500/10 dark:text-amber-300";
    case "review": return "border-violet-200 bg-violet-50 text-violet-700 dark:border-violet-500/30 dark:bg-violet-500/10 dark:text-violet-300";
    case "completed": return "border-emerald-200 bg-emerald-50 text-emerald-700 dark:border-emerald-500/30 dark:bg-emerald-500/10 dark:text-emerald-300";
    case "cancelled": return "border-border bg-muted text-muted-foreground";
  }
}

function TaskChildrenTable({ rows, parentId, lang, disabled, onOpen, actions }: {
  rows: ConciergeTask[];
  parentId: string;
  lang: Lang;
  disabled: boolean;
  onOpen?: (task: ConciergeTask) => void;
  actions?: ReactNode;
}) {
  const labels = copy[lang];
  const statuses = ["open", "in_progress", "on_hold", "review", "completed", "cancelled"] as const;
  const now = new Date();
  const progress = subtaskProgress(rows);
  const dateCell = (value: string | null, overdue = false) => {
    if (!value) return <span className="text-muted-foreground">—</span>;
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return <span className="text-muted-foreground">—</span>;
    return <Badge variant="outline" className={cn("text-[10px] font-normal", overdue ? "border-rose-200 bg-rose-50 text-rose-700" : "bg-muted/15")} title={overdue ? labels.overdue : undefined}><time dateTime={date.toISOString()}>{formatAppDateTime(date)}</time></Badge>;
  };
  const columns: ColumnDef<ConciergeTask>[] = [
    {
      id: "title", label: labels.title, accessor: task => localizeTaskTitle(task.title, lang), required: true, minWidth: 220,
      render: task => <button type="button" className="block min-w-0 max-w-full truncate text-left font-medium text-primary hover:underline disabled:cursor-default disabled:text-foreground disabled:no-underline" title={localizeTaskTitle(task.title, lang)} disabled={disabled || !onOpen} onClick={event => { event.stopPropagation(); onOpen?.(task); }}>{localizeTaskTitle(task.title, lang)}</button>,
    },
    { id: "code", label: labels.code, accessor: conciergeTaskCode, width: 150, render: task => <span className="font-mono text-xs text-muted-foreground">{conciergeTaskCode(task)}</span> },
    {
      id: "kind", label: labels.type, accessor: task => task.kind, width: 115, filterType: "enum",
      filterOptions: [{ value: "task", label: labels.subtask }, { value: "event", label: labels.event }],
      render: task => <Badge variant="outline" className={task.kind === "event" ? "border-violet-200 bg-violet-50 text-violet-700 dark:border-violet-500/30 dark:bg-violet-500/10 dark:text-violet-300" : "border-primary/20 bg-primary/5 text-primary"}>{task.kind === "event" ? labels.event : labels.subtask}</Badge>,
    },
    {
      id: "assignee", label: labels.assignee, accessor: task => task.assigned_to_name, width: 150,
      render: task => <Badge variant="outline" className="min-w-0 max-w-full gap-1.5 bg-muted/15 text-[10px] font-normal text-muted-foreground" title={task.assigned_to_name || labels.noAssignee}><UserRound /><span className="truncate">{task.assigned_to_name || labels.noAssignee}</span></Badge>,
    },
    { id: "start", label: labels.start, accessor: task => task.starts_at, filterType: "date", width: 155, render: task => dateCell(task.starts_at) },
    { id: "end", label: labels.end, accessor: task => task.kind === "event" ? task.ends_at : task.due_at, filterType: "date", width: 155, render: task => dateCell(task.kind === "event" ? task.ends_at : task.due_at, !task.archived_at && isConciergeTaskOverdue(task, now)) },
    {
      id: "status", label: labels.status, accessor: task => task.archived_at ? "archived" : task.status, width: 150, filterType: "enum",
      filterOptions: [...statuses.map(value => ({ value, label: labels[value] })), { value: "archived", label: labels.archivedStatus }],
      render: task => <span className="flex min-w-0 flex-wrap items-center gap-1">
        <Badge variant="outline" className={task.archived_at ? "bg-muted text-muted-foreground" : taskStatusClassName(task.status)}>{task.archived_at ? labels.archivedStatus : labels[task.status]}</Badge>
        {!task.archived_at && isConciergeTaskOverdue(task, now) ? <Badge variant="outline" data-testid={`task-child-overdue-${task.id}`} className="border-rose-200 bg-rose-50 text-rose-700">{labels.overdue}</Badge> : null}
      </span>,
    },
  ];
  return <section data-testid="task-children-table" className="min-w-0" aria-label={labels.children}>
    <DataTableSurface
      key={parentId}
      rows={rows}
      columns={columns}
      rowId={task => task.id}
      storageKey="tasks:children"
      defaultHiddenColumns={["code"]}
      defaultDensity="compact"
      rowHeightOverrides={{ compact: 44 }}
      pagination={{ pageSize: 10, resetKey: parentId }}
      onRowClick={disabled ? undefined : onOpen}
      mobilePrimaryColumnId="title"
      mobileDetailColumnIds={["code", "kind", "assignee", "start", "end", "status"]}
      toolbarStart={<>
        <h3 className="flex shrink-0 items-center gap-2 self-center text-sm font-semibold"><SectionHeading icon={GitBranch}>{labels.children}</SectionHeading></h3>
        {progress.total > 0 ? <Badge variant="outline" data-testid="task-children-progress" className={cn("shrink-0 self-center rounded-full text-[10px]", progress.done === progress.total ? "border-emerald-200 bg-emerald-50 text-emerald-700" : "bg-muted/20 text-muted-foreground")}>{labels.childrenDone}: <span className="ml-1 font-semibold tabular-nums">{progress.done}/{progress.total}</span></Badge> : null}
        {actions ? <div className="flex shrink-0 flex-wrap items-center gap-2">{actions}</div> : null}
      </>}
      emptyState={<p className="px-4 py-6 text-center text-xs text-muted-foreground">{rows.length ? labels.noMatchingChildren : labels.emptyChildren}</p>}
    />
  </section>;
}

function TaskDetailSection({
  icon,
  title,
  count,
  action,
  className,
  children,
}: {
  icon: LucideIcon;
  title: ReactNode;
  count?: number;
  action?: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  return (
    <section className={cn("overflow-hidden rounded-lg bg-card", className)}>
      <div className="flex min-w-0 flex-wrap items-center justify-between gap-x-3 gap-y-1 border-b border-border/60 px-3 py-2">
        <div className="flex min-w-0 items-center gap-2">
          <h3><SectionHeading icon={icon}>{title}</SectionHeading></h3>
          {count !== undefined ? <Badge variant="secondary" className="tabular-nums">{count}</Badge> : null}
        </div>
        {action ? <div className="flex max-w-full flex-wrap items-center gap-2">{action}</div> : null}
      </div>
      {children}
    </section>
  );
}

function TaskDetailRow({ label, value }: { label: ReactNode; value: ReactNode }) {
  return (
    <div className="grid min-w-0 gap-1 px-3 py-2 sm:grid-cols-[minmax(10rem,0.4fr)_minmax(0,1fr)] sm:items-center sm:gap-3">
      <span className="min-w-0 break-words text-xs font-medium text-muted-foreground sm:text-[13px]">{label}</span>
      <div className="min-w-0 break-words text-sm font-medium leading-snug text-foreground">{value}</div>
    </div>
  );
}

export function ConciergeTaskDetailDialog({
  taskId,
  lang,
  open,
  openExpenseOnLoad = false,
  relatedTasks = [],
  onCreateChild,
  onOpenRelated,
  onOpenChange,
  onChanged,
}: {
  taskId: string | null;
  lang: Lang;
  open: boolean;
  openExpenseOnLoad?: boolean;
  relatedTasks?: ConciergeTask[];
  onCreateChild?: (parent: ConciergeTask, kind: "task" | "event") => void;
  onOpenRelated?: (task: ConciergeTask) => void;
  onOpenChange: (open: boolean) => void;
  onChanged: () => void;
}) {
  const labels = copy[lang];
  const { user } = useAuth();
  const isConcierge = user?.role === "concierge";
  // The concierge writes the record of the work; those who lead or bill it read it.
  const showWorkLog = isConcierge
    || ["ceo", "ceo_assistant", "patient_manager", "billing"].includes(user?.role ?? "");
  const workLogLabels = taskWorkLogCopy[lang];
  const canOpenOrders = hasCapability(user, "orders.view");
  const canOpenLeads = hasCapability(user, "leads.view");
  const canOpenServices = hasCapability(user, "services.view");
  const [detail, setDetail] = useState<ConciergeTaskDetail | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [comment, setComment] = useState("");
  const [checklistLabel, setChecklistLabel] = useState("");
  const [editingChecklistId, setEditingChecklistId] = useState<string | null>(null);
  const [checklistDraft, setChecklistDraft] = useState("");
  const [editingCommentId, setEditingCommentId] = useState<string | null>(null);
  const [commentDraft, setCommentDraft] = useState("");
  const [pendingStatus, setPendingStatus] = useState("");
  const [pendingChildDelete, setPendingChildDelete] = useState<{
    kind: "checklist" | "comment";
    id: string;
  } | null>(null);
  const [busy, setBusy] = useState(false);
  const [deleteConfirmOpen, setDeleteConfirmOpen] = useState(false);
  const [expenseSubject, setExpenseSubject] = useState<ConciergeExpenseSubject | null>(null);
  const [expenseContext, setExpenseContext] = useState<ConciergeExpenseContext | null>(null);
  const [expenseItems, setExpenseItems] = useState<ConciergeExpenseItem[]>([]);
  const [expenseLoading, setExpenseLoading] = useState(false);
  const [expenseError, setExpenseError] = useState("");
  const [expenseDialogOpen, setExpenseDialogOpen] = useState(false);
  const [correctingExpense, setCorrectingExpense] = useState<ConciergeExpenseItem | null>(null);
  const [workLogOpen, setWorkLogOpen] = useState(false);
  const [finishingStatus, setFinishingStatus] = useState<string | null>(null);
  const [submittingExpense, setSubmittingExpense] = useState(false);
  const [expenseProgress, setExpenseProgress] = useState(0);
  const canModify = detail ? canModifyConciergeTask(detail.item, user?.id, user?.role) : false;
  const canDelete = detail ? canDeleteConciergeTask(detail.item, user?.id, user?.role) : false;
  const canMarkNotRequired = detail
    ? canMarkConciergeTaskNotRequired(detail.item, user?.id, user?.role)
    : false;
  const [notRequiredConfirmOpen, setNotRequiredConfirmOpen] = useState(false);
  const [parentCloseRequest, setParentCloseRequest] = useState<ParentCloseRequest | null>(null);
  const [tickingId, setTickingId] = useState<string | null>(null);
  const [openChecklistRequest, setOpenChecklistRequest] = useState<OpenChecklistRequest | null>(null);
  const [completionSuggestion, setCompletionSuggestion] = useState<ParentCompletionSuggestion | null>(null);
  const canChangeStatus = detail
    ? canChangeConciergeTaskStatus(detail.item, user?.id, user?.role)
    : false;
  const canCollaborate = canModify || canChangeStatus;
  const commentRequestRef = useRef<{ body: string; requestId: string } | null>(null);
  const checklistRequestRef = useRef<{ label: string; requestId: string } | null>(null);
  const toggleRequestRef = useRef<{ payloadKey: string; requestId: string } | null>(null);
  const expenseLoadSequenceRef = useRef(0);
  const detailLoadSequenceRef = useRef(0);
  const autoExpenseOpenedRef = useRef(false);
  const canReadTaskExpenses = Boolean(
    detail
    && user
    && (user.role === "ceo"
      || user.role === "billing"
      || detail.item.assigned_to === user.id
      || detail.item.assigned_by === user.id),
  );
  const canSubmitTaskExpense = canReadTaskExpenses;
  const expenseTotals = isConcierge ? taskExpenseTotals(expenseItems) : [];
  const taskOverLimit = Boolean(detail?.item.purchase_limit)
    && Number(detail?.item.receipts_total) > Number(detail?.item.purchase_limit);
  const workLogType = showWorkLog
    ? CONCIERGE_TASK_SERVICE_TYPES.find((type) => type === detail?.item.service_type) ?? null
    : null;
  // Who does not read the service record does not read that it was changed.
  const historyEvents = (detail?.history ?? []).filter((event) => showWorkLog || event.event_type !== "work_log_updated");
  const workLogSpent = showWorkLog ? formatSpentMinutes(detail?.item.spent_minutes, lang) : null;
  const hasWorkLog = Boolean(workLogType || workLogSpent || detail?.item.work_summary || typeof detail?.item.mileage_km === "number");
  // A task given by the office is not his to edit, but the record of his work is.
  const canRecordWorkLog = isConcierge
    && Boolean(detail && !detail.item.archived_at)
    && canRecordTaskWorkLog(detail?.item, user?.id);
  const checklistDirty = Boolean(editingChecklistId && checklistDraft.trim() !== detail?.checklist.find((item) => item.id === editingChecklistId)?.label);
  const commentDirty = Boolean(editingCommentId && commentDraft.trim() !== detail?.comments.find((item) => item.id === editingCommentId)?.body);
  const statusDirty = Boolean(detail && pendingStatus && pendingStatus !== detail.item.status);
  const hasUnsavedChanges = statusDirty || checklistDirty || commentDirty || Boolean(comment.trim() || checklistLabel.trim());
  const childTasks = detail ? relatedTasks.filter((task) => task.parent_task_id === detail.item.id) : [];
  const parentTask = detail ? relatedTasks.find((task) => task.id === detail.item.parent_task_id) : undefined;

  const load = useCallback(async (background = false, preserveError = false) => {
    if (!open || !taskId) return;
    const sequence = ++detailLoadSequenceRef.current;
    setLoading(true);
    if (!preserveError) setError("");
    try {
      const payload = await apiFetch<ConciergeTaskDetail>(`/concierge-operational-items/${taskId}`, { forceFresh: true });
      if (sequence !== detailLoadSequenceRef.current) return;
      setDetail(payload);
      if (!background) setPendingStatus("");
    } catch (loadError) {
      if (sequence === detailLoadSequenceRef.current) {
        if (loadError instanceof ApiRequestError && [403, 404].includes(loadError.status ?? 0)) {
          setDetail(null);
          setError(labels.unavailable);
        } else setError(conciergeTaskErrorMessage(loadError, lang, labels.loading));
      }
    } finally {
      if (sequence === detailLoadSequenceRef.current) setLoading(false);
    }
  }, [labels.loading, labels.unavailable, lang, open, taskId]);

  useTaskRealtimeRefresh(() => { void load(true); }, {
    taskId,
    enabled: open && Boolean(taskId),
    busy: busy || loading || expenseDialogOpen || workLogOpen || submittingExpense,
  });

  useEffect(() => {
    if (!open) {
      detailLoadSequenceRef.current += 1;
      setLoading(false);
      return;
    }
    setDetail(null);
    setComment("");
    setChecklistLabel("");
    setEditingChecklistId(null);
    setChecklistDraft("");
    setEditingCommentId(null);
    setCommentDraft("");
    setPendingStatus("");
    setDeleteConfirmOpen(false);
    setWorkLogOpen(false);
    setPendingChildDelete(null);
    autoExpenseOpenedRef.current = false;
    commentRequestRef.current = null;
    checklistRequestRef.current = null;
    toggleRequestRef.current = null;
    void load();
    return () => {
      detailLoadSequenceRef.current += 1;
      setLoading(false);
    };
  }, [load, open]);

  useEffect(() => {
    const task = detail?.item;
    const loadSequence = expenseLoadSequenceRef.current + 1;
    expenseLoadSequenceRef.current = loadSequence;
    setExpenseDialogOpen(false);
    setCorrectingExpense(null);
    setExpenseSubject(null);
    setExpenseContext(null);
    setExpenseItems([]);
    setExpenseError("");
    setExpenseProgress(0);

    if (!open || !task || !canReadTaskExpenses) {
      setExpenseLoading(false);
      return;
    }

    setExpenseSubject({
      id: task.id,
      patient_name: task.patient_name || "",
      patient_pid: "",
      provider_name: task.provider_name,
      vendor_name: task.external_assignee_name,
      currency: "EUR",
      status: task.status,
    });
    let cancelled = false;
    setExpenseLoading(true);
    void Promise.allSettled([
      getTaskExpenseContext(task.id),
      getTaskExpenses(task.id),
    ])
      .then(([contextResult, historyResult]) => {
        if (cancelled || expenseLoadSequenceRef.current !== loadSequence) return;
        if (contextResult.status === "fulfilled") {
          const context = contextResult.value;
          setExpenseSubject({
            id: task.id,
            patient_name: context.patient?.display_name || task.patient_name || "",
            patient_pid: context.patient?.pid || "",
            provider_name: task.provider_name,
            vendor_name: task.external_assignee_name,
            currency: context.task?.currency || context.service?.currency || "EUR",
            status: task.status,
          });
          setExpenseContext(context);
        }
        if (historyResult.status === "fulfilled") {
          setExpenseItems(historyResult.value.items);
        }
        if (contextResult.status === "rejected" || historyResult.status === "rejected") {
          setExpenseError(labels.expenseLoadFailed);
        }
      })
      .finally(() => {
        if (!cancelled && expenseLoadSequenceRef.current === loadSequence) setExpenseLoading(false);
      });
    return () => {
      cancelled = true;
      expenseLoadSequenceRef.current += 1;
    };
  }, [canReadTaskExpenses, detail?.item, labels.expenseLoadFailed, open]);

  useEffect(() => {
    if (!open || !openExpenseOnLoad || expenseLoading || !canSubmitTaskExpense || !expenseSubject) return;
    if (autoExpenseOpenedRef.current) return;
    autoExpenseOpenedRef.current = true;
    setExpenseDialogOpen(true);
  }, [canSubmitTaskExpense, expenseLoading, expenseSubject, open, openExpenseOnLoad]);

  async function addComment() {
    if (!taskId || !canCollaborate || !comment.trim() || busy) return;
    const body = comment.trim();
    const requestId = commentRequestRef.current?.body === body
      ? commentRequestRef.current.requestId
      : crypto.randomUUID();
    commentRequestRef.current = { body, requestId };
    setBusy(true);
    setError("");
    try {
      const row = await apiFetch<ConciergeTaskComment>(`/concierge-operational-items/${taskId}/comments`, {
        method: "POST",
        body: JSON.stringify({ request_id: requestId, body }),
      });
      setDetail((current) => {
        if (!current || current.comments.some((entry) => entry.id === row.id)) return current;
        return {
          ...current,
          comments: [...current.comments, row],
          item: { ...current.item, comment_count: current.item.comment_count + 1 },
        };
      });
      setComment("");
      commentRequestRef.current = null;
      clearApiCache("/concierge-operational-items");
      onChanged();
    } catch (mutationError) {
      setError(conciergeTaskErrorMessage(mutationError, lang, labels.addComment));
    } finally {
      setBusy(false);
    }
  }

  async function addChecklistItem() {
    if (!taskId || !canCollaborate || !checklistLabel.trim() || busy) return;
    const label = checklistLabel.trim();
    const requestId = checklistRequestRef.current?.label === label
      ? checklistRequestRef.current.requestId
      : crypto.randomUUID();
    checklistRequestRef.current = { label, requestId };
    setBusy(true);
    setError("");
    try {
      const row = await apiFetch<ConciergeTaskChecklistItem>(`/concierge-operational-items/${taskId}/checklist`, {
        method: "POST",
        body: JSON.stringify({ request_id: requestId, label }),
      });
      setDetail((current) => {
        if (!current || current.checklist.some((entry) => entry.id === row.id)) return current;
        return {
          ...current,
          checklist: [...current.checklist, row],
          item: { ...current.item, checklist_total: current.item.checklist_total + 1 },
        };
      });
      setChecklistLabel("");
      checklistRequestRef.current = null;
      clearApiCache("/concierge-operational-items");
      onChanged();
    } catch (mutationError) {
      setError(conciergeTaskErrorMessage(mutationError, lang, labels.addChecklist));
    } finally {
      setBusy(false);
    }
  }

  async function toggleChecklist(item: ConciergeTaskChecklistItem) {
    if (!taskId || !canCollaborate || busy) return;
    const completed = !item.is_completed;
    const payloadKey = `${item.id}:${completed}`;
    const requestId = toggleRequestRef.current?.payloadKey === payloadKey
      ? toggleRequestRef.current.requestId
      : crypto.randomUUID();
    toggleRequestRef.current = { payloadKey, requestId };
    setBusy(true);
    setError("");
    try {
      const row = await apiFetch<ConciergeTaskChecklistItem>(`/concierge-operational-items/${taskId}/checklist/${item.id}/toggle`, {
        method: "POST",
        body: JSON.stringify({ request_id: requestId, completed }),
      });
      setDetail((current) => {
        if (!current) return current;
        const checklist = current.checklist.map((entry) => entry.id === row.id ? row : entry);
        return {
          ...current,
          checklist,
          item: {
            ...current.item,
            checklist_completed: checklist.filter((entry) => entry.is_completed).length,
          },
        };
      });
      toggleRequestRef.current = null;
      clearApiCache("/concierge-operational-items");
      onChanged();
    } catch (mutationError) {
      setError(conciergeTaskErrorMessage(mutationError, lang, labels.checklist));
    } finally {
      setBusy(false);
    }
  }

  async function updateChecklistItem(item: ConciergeTaskChecklistItem) {
    if (!taskId || !canCollaborate || busy || !checklistDirty || !checklistDraft.trim()) return;
    setBusy(true);
    setError("");
    try {
      const row = await apiFetch<ConciergeTaskChecklistItem>(`/concierge-operational-items/${taskId}/checklist/${item.id}/update`, {
        method: "POST",
        body: JSON.stringify({ request_id: crypto.randomUUID(), label: checklistDraft.trim() }),
      });
      setDetail((current) => current ? {
        ...current,
        checklist: current.checklist.map((entry) => entry.id === row.id ? row : entry),
      } : current);
      setEditingChecklistId(null);
      setChecklistDraft("");
      clearApiCache("/concierge-operational-items");
      onChanged();
    } catch (mutationError) {
      setError(conciergeTaskErrorMessage(mutationError, lang, labels.edit));
    } finally {
      setBusy(false);
    }
  }

  async function updateCommentItem(item: ConciergeTaskComment) {
    if (!taskId || item.created_by !== user?.id || busy || !commentDirty || !commentDraft.trim()) return;
    setBusy(true);
    setError("");
    try {
      const row = await apiFetch<ConciergeTaskComment>(`/concierge-operational-items/${taskId}/comments/${item.id}/update`, {
        method: "POST",
        body: JSON.stringify({ request_id: crypto.randomUUID(), body: commentDraft.trim() }),
      });
      setDetail((current) => current ? {
        ...current,
        comments: current.comments.map((entry) => entry.id === row.id ? row : entry),
      } : current);
      setEditingCommentId(null);
      setCommentDraft("");
      clearApiCache("/concierge-operational-items");
      onChanged();
    } catch (mutationError) {
      setError(conciergeTaskErrorMessage(mutationError, lang, labels.edit));
    } finally {
      setBusy(false);
    }
  }

  async function deleteChildItem() {
    if (!taskId || !pendingChildDelete || busy) return;
    const target = pendingChildDelete;
    setBusy(true);
    setError("");
    try {
      const path = target.kind === "comment"
        ? `/concierge-operational-items/${taskId}/comments/${target.id}/delete`
        : `/concierge-operational-items/${taskId}/checklist/${target.id}/delete`;
      await apiFetch<void>(path, {
        method: "POST",
        body: JSON.stringify({ request_id: crypto.randomUUID() }),
      });
      setDetail((current) => {
        if (!current) return current;
        if (target.kind === "comment") {
          return {
            ...current,
            comments: current.comments.filter((entry) => entry.id !== target.id),
            item: { ...current.item, comment_count: Math.max(0, current.item.comment_count - 1) },
          };
        }
        const removed = current.checklist.find((entry) => entry.id === target.id);
        return {
          ...current,
          checklist: current.checklist.filter((entry) => entry.id !== target.id),
          item: {
            ...current.item,
            checklist_total: Math.max(0, current.item.checklist_total - 1),
            checklist_completed: Math.max(0, current.item.checklist_completed - (removed?.is_completed ? 1 : 0)),
          },
        };
      });
      setPendingChildDelete(null);
      clearApiCache("/concierge-operational-items");
      onChanged();
    } catch (mutationError) {
      setPendingChildDelete(null);
      setError(conciergeTaskErrorMessage(mutationError, lang, labels.delete));
    } finally {
      setBusy(false);
    }
  }

  async function deleteTask() {
    if (!taskId || !canDelete || busy) return;
    setBusy(true);
    setError("");
    try {
      await apiFetch<void>(`/concierge-operational-items/${taskId}`, { method: "DELETE" });
      clearApiCache("/concierge-operational-items");
      setDeleteConfirmOpen(false);
      onOpenChange(false);
      onChanged();
    } catch (deleteError) {
      setDeleteConfirmOpen(false);
      setError(conciergeTaskErrorMessage(deleteError, lang, labels.delete));
    } finally {
      setBusy(false);
    }
  }

  async function markNotRequired() {
    const path = detail ? conciergeTaskNotRequiredPath(detail.item) : null;
    if (!taskId || !path || !canMarkNotRequired || busy) return;
    setBusy(true);
    setError("");
    try {
      await apiFetch(path, { method: "POST" });
      clearApiCache("/concierge-operational-items");
      clearApiCache(path.replace(/\/[^/]+\/not-required$/, ""));
      setNotRequiredConfirmOpen(false);
      await load();
      onChanged();
    } catch (notRequiredError) {
      setNotRequiredConfirmOpen(false);
      setError(conciergeTaskErrorMessage(notRequiredError, lang, labels.notRequired));
    } finally {
      setBusy(false);
    }
  }

  async function changeStatus(checklistConfirmed = false) {
    if (!taskId || !detail || !canChangeStatus || busy || !pendingStatus || pendingStatus === detail.item.status) return;
    if (pendingStatus === "archive") {
      await changeArchiveState(true);
      return;
    }
    const status = pendingStatus;
    if (!checklistConfirmed && needsOpenChecklistConfirmation(detail.item, status)) {
      setOpenChecklistRequest({ task: detail.item, run: () => changeStatus(true) });
      return;
    }
    const closeStatus = subtaskCloseStatus(status);
    const openChildren = closeStatus ? openSubtaskCount(detail.item, relatedTasks) : 0;
    if (openChildren > 0 && closeStatus) {
      setParentCloseRequest({
        task: detail.item,
        openCount: openChildren,
        archive: false,
        status: closeStatus,
        run: (closeChildren) => applyStatus(status, closeChildren),
      });
      return;
    }
    if (isConcierge && needsWorkReport(detail.item, status, user?.id)) {
      setFinishingStatus(status);
      setWorkLogOpen(true);
      return;
    }
    await applyStatus(status, false);
  }

  async function applyStatus(status: string, closeChildren: boolean, reported?: ConciergeTask) {
    if (!taskId || !detail) return;
    const item = reported ?? detail.item;
    setBusy(true);
    setError("");
    try {
      const closeStatus = subtaskCloseStatus(status);
      let skippedNotice: string | null = null;
      if (closeChildren && closeStatus) {
        skippedNotice = skippedSubtasksNotice(await closeOpenSubtasks(taskId, closeStatus), lang);
      }
      if (skippedNotice) setError(skippedNotice);
      await apiFetch(`/concierge-operational-items/${taskId}/status`, {
        method: "POST",
        body: JSON.stringify({
          expected_updated_at: item.updated_at,
          status,
        }),
      });
      clearApiCache("/concierge-operational-items");
      await load(false, Boolean(skippedNotice));
      if (skippedNotice) setError(skippedNotice);
      onChanged();
      if (status === "completed" && item.parent_task_id) {
        const suggestion = await completableParentAfterChild(item, user?.id, user?.role);
        if (suggestion && (suggestion.canComplete || onOpenRelated)) setCompletionSuggestion(suggestion);
      }
    } catch (statusError) {
      setError(conciergeTaskErrorMessage(statusError, lang, labels.status));
      if (statusError instanceof ApiRequestError && (statusError.status ?? 500) < 500) {
        setPendingStatus("");
      }
    } finally {
      setBusy(false);
    }
  }

  async function tickChild(task: ConciergeTask) {
    if (busy) return;
    // Something inside is still open: that is decided on the subtask itself.
    const closing = task.status !== "completed" && task.status !== "review";
    if (closing && onOpenRelated && (openChecklistCount(task) > 0 || openSubtaskCount(task, relatedTasks) > 0)) {
      onOpenRelated(task);
      return;
    }
    setBusy(true);
    setTickingId(task.id);
    setError("");
    try {
      await tickSubtask(task, user?.id, user?.role);
    } catch (tickError) {
      setError(conciergeTaskErrorMessage(tickError, lang, labels.status));
    } finally {
      clearApiCache("/concierge-operational-items");
      onChanged();
      setTickingId(null);
      setBusy(false);
    }
  }

  async function completeParent(parent: ConciergeTask) {
    setBusy(true);
    setError("");
    try {
      await completeParentTask(parent, user?.id, user?.role);
      onChanged();
    } catch (completeError) {
      setError(conciergeTaskErrorMessage(completeError, lang, labels.status));
    } finally {
      setBusy(false);
    }
  }

  async function changeArchiveState(archive: boolean, closeChildren?: boolean) {
    if (!taskId || !detail || !canModify || busy) return;
    if (archive ? detail.item.status !== "completed" || Boolean(detail.item.archived_at) : !detail.item.archived_at) return;
    const openChildren = archive && closeChildren === undefined ? openSubtaskCount(detail.item, relatedTasks) : 0;
    if (openChildren > 0) {
      setParentCloseRequest({
        task: detail.item,
        openCount: openChildren,
        archive: true,
        run: (choice) => changeArchiveState(true, choice),
      });
      return;
    }
    setBusy(true);
    setError("");
    try {
      let skippedNotice: string | null = null;
      if (archive && closeChildren) {
        skippedNotice = skippedSubtasksNotice(await closeOpenSubtasks(taskId, "completed"), lang);
      }
      const updated = await apiFetch<ConciergeTask>(`/concierge-operational-items/${taskId}/${archive ? "archive" : "restore"}`, { method: "POST" });
      setDetail((current) => current?.item.id === updated.id ? { ...current, item: updated } : current);
      setPendingStatus(updated.status);
      clearApiCache("/concierge-operational-items");
      onChanged();
      await load(false, Boolean(skippedNotice));
      if (skippedNotice) setError(skippedNotice);
    } catch (archiveError) {
      setError(conciergeTaskErrorMessage(archiveError, lang, archive ? labels.archiveAction : labels.restoreAction));
    } finally {
      setBusy(false);
    }
  }

  async function submitLinkedExpense(
    input: ConciergeExpenseSubmitInput,
  ): Promise<ConciergeExpenseMutationResponse> {
    if (!taskId || !expenseSubject || submittingExpense || !canSubmitTaskExpense) {
      throw new Error(labels.expenseLoadFailed);
    }
    setSubmittingExpense(true);
    setExpenseError("");
    setExpenseProgress(0);
    try {
      const response = await uploadTaskExpense(
        taskId,
        input,
        setExpenseProgress,
        correctingExpense?.id ?? null,
      );
      setExpenseItems((current) => [
        response.item,
        ...current.filter((item) => item.id !== response.item.id && item.id !== correctingExpense?.id),
      ]);
      clearApiCache(`/tasks/${taskId}/expenses`);
      onChanged();
      // The whole task: the receipts' sum and the limit change with the history.
      void load(true);
      return response;
    } catch (submitError) {
      setExpenseError(
        conciergeExpenseSubmitErrorMessage(submitError, lang, labels.expenseLoadFailed),
      );
      throw submitError;
    } finally {
      setSubmittingExpense(false);
    }
  }

  async function downloadLinkedExpenseReceipt(item: ConciergeExpenseItem) {
    if (!taskId || !item.receipt) return;
    setExpenseError("");
    try {
      await downloadTaskExpenseReceipt(
        taskId,
        item.id,
        item.receipt.original_filename,
      );
    } catch (downloadError) {
      setExpenseError(
        downloadError instanceof Error ? downloadError.message : labels.expenseLoadFailed,
      );
      throw downloadError;
    }
  }

  const plannedEnd = detail?.item.kind === "event" ? detail.item.ends_at : detail?.item.due_at;
  const expensePayerText = (item: ConciergeExpenseItem) => {
    if (item.from_advance) return labels.paidFromAdvance;
    if (item.paid_account_name) return `${payerCopy[lang].card}: ${item.paid_account_name}`;
    if (item.paid_by_submitter) return item.submitted_by.id === user?.id ? labels.paidSelf : `${labels.paidByPerson}: ${item.submitted_by.display_name ?? "—"}`;
    return { patient: labels.paidPatient, agency: labels.paidAgency, unpaid: labels.unpaid }[item.paid_by];
  };
  const expenseVatText = (item: ConciergeExpenseItem) => {
    const rate = expenseVatRate(item);
    return `${labels.vat} ${rate === null ? expenseMoney(item.amount_vat, item.currency) : `${rate} %`}`;
  };
  const childActions = onCreateChild && detail && detail.item.kind === "task" && canCollaborate && !detail.item.archived_at && !["completed", "cancelled"].includes(detail.item.status) ? (
                    <>
                      <Button type="button" size="sm" className="h-8" disabled={busy || hasUnsavedChanges} onClick={() => onCreateChild(detail.item, "task")}><Plus />{labels.subtask}</Button>
                      <Button type="button" size="sm" className="h-8" disabled={busy || hasUnsavedChanges} onClick={() => onCreateChild(detail.item, "event")}><Plus />{labels.event}</Button>
                    </>
                  ) : undefined;
  // The concierge ticks off subtasks; a checklist shows only once it has steps.
  const showChecklist = !isConcierge || (detail?.checklist.length ?? 0) > 0;
  const childrenList = isConcierge && (childTasks.length > 0 || childActions) ? (
    <TaskChildrenList
      rows={childTasks}
      lang={lang}
      userId={user?.id}
      userRole={user?.role}
      disabled={busy || hasUnsavedChanges}
      tickingId={tickingId}
      actions={childActions}
      onTick={(task) => void tickChild(task)}
      onOpen={onOpenRelated}
    />
  ) : null;
  const childrenTable = detail ? (
    <TaskChildrenTable
      rows={childTasks}
      parentId={detail.item.id}
      lang={lang}
      disabled={busy || hasUnsavedChanges}
      onOpen={onOpenRelated}
      actions={childActions}
    />
  ) : null;

  return (
    <>
      <Dialog
        open={open && !openExpenseOnLoad && !expenseDialogOpen && !workLogOpen}
        dirty={hasUnsavedChanges}
        onOpenChange={onOpenChange}
      >
      <DialogContent className={cn(conciergeDialogContentClassName, (canDelete || canMarkNotRequired || statusDirty) && "grid-rows-[auto_minmax(0,1fr)_auto]")} style={{ maxWidth: "64rem" }}>
        <ConciergeDialogHeader
          icon={ListChecks}
          title={detail ? localizeTaskTitle(detail.item.title, lang) : labels.loading}
          meta={detail ? <><Badge variant="outline" className="rounded-full font-mono text-muted-foreground">{conciergeTaskCode(detail.item)}</Badge><Badge variant="outline" className={detail.item.archived_at ? "bg-muted text-muted-foreground" : taskStatusClassName(detail.item.status)}>{detail.item.archived_at ? labels.archivedStatus : labels[detail.item.status]}</Badge>{showChecklist ? <Badge variant="secondary" className="rounded-full" data-testid="task-detail-checklist-progress" title={`${labels.checklist}: ${detail.item.checklist_completed}/${detail.item.checklist_total}`}>{labels.checklist}: {detail.item.checklist_completed}/{detail.item.checklist_total}</Badge> : null}</> : undefined}
        />
        <ConciergeDialogBody>
          {error ? <p role="alert" className="mb-4 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-rose-700">{error}</p> : null}
          {loading && !detail ? <div className="flex items-center justify-center py-8 text-sm text-muted-foreground"><LoaderCircle className="mr-2 animate-spin" />{labels.loading}</div> : null}
          {detail ? (
            <div className="space-y-3">
              {onOpenRelated && parentTask ? (
                <Button type="button" variant="outline" size="sm" className="max-w-full" disabled={busy || hasUnsavedChanges} onClick={() => onOpenRelated(parentTask)}>
                  <ArrowLeft />{labels.parentTask}
                </Button>
              ) : null}
              {!isConcierge && childTasks.length > 0 ? childrenTable : null}
              <TaskDetailSection
                icon={ClipboardList}
                title={labels.overview}
                action={canRecordWorkLog ? (
                  <Button type="button" size="sm" className="h-8" variant={hasWorkLog ? "outline" : "default"} disabled={busy || hasUnsavedChanges} onClick={() => setWorkLogOpen(true)}>
                    {hasWorkLog ? <Pencil /> : <Plus />}{hasWorkLog ? workLogLabels.changeRecord : workLogLabels.addRecord}
                  </Button>
                ) : undefined}
              >
                <div className="divide-y divide-border/60">
                  <TaskDetailRow label={labels.assignee} value={detail.item.assigned_to_name} />
                  {detail.item.starts_at ? <TaskDetailRow label={labels.start} value={dateTime(detail.item.starts_at)} /> : null}
                  {plannedEnd ? <TaskDetailRow label={labels.end} value={dateTime(plannedEnd)} /> : null}
                  {detail.item.reminder_at ? <TaskDetailRow label={labels.reminder} value={dateTime(detail.item.reminder_at)} /> : null}
                  {detail.item.note?.trim() ? <TaskDetailRow label={labels.note} value={<p className="whitespace-pre-wrap">{localizeTaskNote(detail.item.note, lang)}</p>} /> : null}
                  {workLogType ? <TaskDetailRow label={workLogLabels.serviceType} value={conciergeTaskServiceTypeLabel(workLogType, lang)} /> : null}
                  {workLogType ? TASK_WORK_LOG_DETAIL_KEYS[workLogType].map((key) => detail.item.service_details?.[key]
                    ? <TaskDetailRow key={key} label={workLogLabels[key]} value={detail.item.service_details[key]} />
                    : null) : null}
                  {showWorkLog && detail.item.work_summary && detail.item.work_summary.trim() !== detail.item.service_details?.purchased_items?.trim() ? <TaskDetailRow label={workLogLabels.workDone} value={detail.item.work_summary} /> : null}
                  {showWorkLog && formatWorkMoment(detail.item) ? <TaskDetailRow label={workLogLabels.workDate} value={formatWorkMoment(detail.item)} /> : null}
                  {workLogSpent ? <TaskDetailRow label={workLogLabels.spentTime} value={workLogSpent} /> : null}
                  {showWorkLog && typeof detail.item.mileage_km === "number" ? <TaskDetailRow label={workLogLabels.mileage} value={`${detail.item.mileage_km} ${workLogLabels.km}`} /> : null}
                  {detail.item.purchase_limit ? (
                    <TaskDetailRow
                      label={labels.purchaseLimit}
                      value={(
                        <span className="flex flex-wrap items-center gap-x-3 gap-y-1" data-testid="task-purchase-limit-row">
                          <span className="money">{formatMoneyAmount(detail.item.purchase_limit, detail.item.currency)}</span>
                          <span className={cn("text-muted-foreground", taskOverLimit && "text-amber-700 dark:text-amber-300")}>
                            {labels.receiptsTotal}: <span className="money">{formatMoneyAmount(detail.item.receipts_total ?? 0, detail.item.currency)}</span>{taskOverLimit ? ` — ${labels.overLimit}` : ""}
                          </span>
                        </span>
                      )}
                    />
                  ) : null}
                  {detail.item.location?.trim() ? <TaskDetailRow label={labels.location} value={detail.item.location} /> : null}
                  <TaskDetailRow
                    label={labels.status}
                    value={detail.item.archived_at ? (
                      <div className="flex flex-wrap items-center gap-2">
                        <Badge variant="outline" className="rounded-full">{labels.archivedStatus}</Badge>
                        {canModify ? <Button type="button" size="sm" variant="outline" disabled={busy} onClick={() => void changeArchiveState(false)}><ArchiveRestore />{labels.restoreAction}</Button> : null}
                      </div>
                    ) : canChangeStatus ? (
                      <SelectField
                        className="h-9 min-w-40"
                        value={pendingStatus || detail.item.status}
                        disabled={busy || Boolean(detail.item.archived_at)}
                        aria-label={labels.status}
                        options={[
                          ...availableConciergeTaskStatuses(detail.item, user?.id, user?.role).map((status) => ({
                            value: status,
                            label: labels[status],
                          })),
                          ...(detail.item.status === "completed" && canModify ? [{ value: "archive", label: labels.archiveAction }] : []),
                        ]}
                        onValueChange={setPendingStatus}
                      />
                    ) : (
                      <Badge variant="outline" className={taskStatusClassName(detail.item.status)}>{labels[detail.item.status]}</Badge>
                    )}
                  />
                  <TaskDetailRow label={labels.priority} value={<Badge variant="outline" className={cn("rounded-full", taskPriorityClassName(detail.item.priority))}>{labels[detail.item.priority as keyof typeof labels] ?? detail.item.priority}</Badge>} />
                  <TaskDetailRow label={labels.category} value={<Badge variant="outline" className={cn("rounded-full", taskAudienceClassName(detail.item.task_audience))}>{detail.item.task_audience === "external" ? labels.external : labels.internal}</Badge>} />
                </div>
              </TaskDetailSection>

              {detail.item.concierge_service_id && !detail.item.archived_at ? (
                <div className="flex flex-wrap justify-end gap-2" data-testid="task-detail-service-booking">
                  <ConciergeServiceBookingActionById
                    serviceId={detail.item.concierge_service_id}
                    lang={lang}
                    onBooked={() => {
                      void load(true);
                      onChanged();
                    }}
                  />
                </div>
              ) : null}

              {(detail.item.concierge_service_id && canOpenServices) || (detail.item.patient_id && detail.item.patient_name) || (detail.item.order_id && canOpenOrders) || (detail.item.lead_id && canOpenLeads) || (detail.item.provider_id && detail.item.provider_name) || (detail.item.project_id && detail.item.project_name) || detail.item.task_audience === "external" ? (
                <TaskDetailSection icon={Link2} title={labels.links}>
                  <div className="divide-y divide-border/60">
                    {detail.item.concierge_service_id && canOpenServices ? (
                      <StaffLink to={`/services?service=${detail.item.concierge_service_id}`} data-testid="task-detail-service-link" className="group flex items-center gap-2 px-3 py-2 transition-colors hover:bg-muted/20">
                        <span className="flex shrink-0 items-center justify-center text-foreground"><ReceiptText className="size-5" /></span>
                        <span className="min-w-0 flex-1"><span className="block text-[13px] font-medium text-muted-foreground">{labels.service}</span><strong className="block truncate text-sm">{labels.openService}</strong></span>
                        <ExternalLink className="size-4 shrink-0 text-muted-foreground transition-colors group-hover:text-[var(--brand)]" />
                      </StaffLink>
                    ) : null}
                    {detail.item.order_id && canOpenOrders ? (
                      <StaffLink to={`/orders/${encodeURIComponent(detail.item.order_id)}`} data-testid="task-detail-order-link" className="group flex items-center gap-2 px-3 py-2 transition-colors hover:bg-muted/20">
                        <span className="flex shrink-0 items-center justify-center text-foreground"><ClipboardList className="size-5" /></span>
                        <span className="min-w-0 flex-1"><span className="block text-[13px] font-medium text-muted-foreground">{labels.order}</span><strong className="block truncate text-sm">{detail.item.order_number || "—"}</strong></span>
                        <ExternalLink className="size-4 shrink-0 text-muted-foreground transition-colors group-hover:text-[var(--brand)]" />
                      </StaffLink>
                    ) : null}
                    {detail.item.lead_id && canOpenLeads ? (
                      <StaffLink to={`/leads?lead=${encodeURIComponent(detail.item.lead_id)}`} data-testid="task-detail-lead-link" className="group flex items-center gap-2 px-3 py-2 transition-colors hover:bg-muted/20">
                        <span className="flex shrink-0 items-center justify-center text-foreground"><ClipboardList className="size-5" /></span>
                        <span className="min-w-0 flex-1"><span className="block text-[13px] font-medium text-muted-foreground">{lang === "de" ? "Lead" : "Лид"}</span><strong className="block truncate text-sm">{detail.item.lead_name || "—"}</strong></span>
                        <ExternalLink className="size-4 shrink-0 text-muted-foreground transition-colors group-hover:text-[var(--brand)]" />
                      </StaffLink>
                    ) : null}
                    {detail.item.patient_id && detail.item.patient_name ? (
                      <StaffLink to={`/patients/${detail.item.patient_id}`} className="group flex items-center gap-2 px-3 py-2 transition-colors hover:bg-muted/20">
                        <span className="min-w-0 flex-1"><span className="block text-[13px] font-medium text-muted-foreground">{labels.patient}</span><strong className="block truncate text-sm">{detail.item.patient_name}</strong><span className="mt-0.5 flex items-center gap-1 text-xs text-muted-foreground"><Cake className="size-3" />{labels.birthDate}: {dateOnly(detail.item.patient_birth_date)}</span></span>
                        <ExternalLink className="size-4 shrink-0 text-muted-foreground transition-colors group-hover:text-[var(--brand)]" />
                      </StaffLink>
                    ) : null}
                    {detail.item.provider_id && detail.item.provider_name ? (
                      <StaffLink to={`/providers/${detail.item.provider_id}`} className="group flex items-center gap-2 px-3 py-2 transition-colors hover:bg-muted/20">
                        <span className="flex shrink-0 items-center justify-center text-foreground"><Building2 className="size-5" /></span>
                        <span className="min-w-0 flex-1"><span className="block text-[13px] font-medium text-muted-foreground">{labels.provider}</span><strong className="block truncate text-sm">{detail.item.provider_name}</strong><span className="block truncate text-xs text-muted-foreground">{[detail.item.provider_phone, detail.item.provider_email].filter(Boolean).join(" · ") || "—"}</span></span>
                        <ExternalLink className="size-4 shrink-0 text-muted-foreground transition-colors group-hover:text-[var(--brand)]" />
                      </StaffLink>
                    ) : null}
                    {detail.item.project_id && detail.item.project_name ? (
                      <StaffLink to={`/projects?project=${detail.item.project_id}`} className="group flex items-center gap-2 px-3 py-2 transition-colors hover:bg-muted/20">
                        <span className="flex shrink-0 items-center justify-center text-foreground"><FolderKanban className="size-5" /></span>
                        <span className="min-w-0 flex-1"><span className="block text-[13px] font-medium text-muted-foreground">{labels.project}</span><strong className="block truncate text-sm">{detail.item.project_name}</strong></span>
                        <ExternalLink className="size-4 shrink-0 text-muted-foreground transition-colors group-hover:text-[var(--brand)]" />
                      </StaffLink>
                    ) : null}
                    {detail.item.task_audience === "external" ? <TaskDetailRow label={labels.externalAssignee} value={<><p>{detail.item.external_assignee_name || "—"}</p><p className="mt-0.5 text-xs font-normal text-muted-foreground">{[detail.item.external_assignee_phone, detail.item.external_assignee_email].filter(Boolean).join(" · ")}</p></>} /> : null}
                  </div>
                </TaskDetailSection>
              ) : null}

              {childrenList}

              {canReadTaskExpenses ? (
                <TaskDetailSection
                  icon={ReceiptText}
                  title={labels.expenses}
                  action={canSubmitTaskExpense ? (
                    <Button
                      type="button"
                      size="sm"
                      className="h-8"
                      disabled={expenseLoading || submittingExpense || !expenseSubject || Boolean(detail.item.archived_at)}
                      onClick={() => { setCorrectingExpense(null); setExpenseDialogOpen(true); }}
                    >
                      {expenseLoading ? <LoaderCircle className="animate-spin" /> : <ReceiptText />}
                      {labels.addExpense}
                    </Button>
                  ) : undefined}
                >
                  {expenseError ? (
                    <p role="alert" className="border-b border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs text-rose-700">
                      {expenseError}
                    </p>
                  ) : null}
                  {expenseLoading ? (
                    <div className="flex items-center justify-center gap-2 px-3.5 py-6 text-xs text-muted-foreground">
                      <LoaderCircle className="size-4 animate-spin" />
                      {labels.loading}
                    </div>
                  ) : expenseItems.length === 0 ? (
                    <p className="px-3 py-3 text-center text-xs text-muted-foreground">{labels.emptyExpenses}</p>
                  ) : (
                    <div className="divide-y divide-border/60">
                      {expenseItems.map((item) => {
                        const heading = expenseHeading(item, detail.item.service_details?.purchased_items);
                        return (
                        <article key={item.id} className="flex flex-col gap-2 px-3.5 py-2.5 sm:flex-row sm:items-center sm:justify-between">
                          <div className="min-w-0">
                            <div className="flex flex-wrap items-center gap-2">
                              <strong className="min-w-0 break-words text-sm text-foreground">{heading.title}</strong>
                              <Badge variant="outline" className={cn("rounded-full text-[10px]", expenseStatusClassName(item.status))}>
                                {labels[item.status]}
                              </Badge>
                            </div>
                            <p className="mt-1 text-xs text-muted-foreground">
                              {dateOnly(item.expense_date)} · {expensePayerText(item)} · {expenseVatText(item)}{item.billing_suggestion ? ` · ${billingSuggestionCopy[lang].label}: ${billingSuggestionCopy[lang][item.billing_suggestion]}` : ""}{item.corrected ? ` · ${labels.corrected}` : ""}
                            </p>
                            {heading.detail ? <p className="mt-0.5 break-words text-xs text-foreground">{heading.detail}</p> : null}
                            {expenseDecisionReason(item) ? (
                              <p className="mt-1 whitespace-pre-wrap break-words text-xs text-foreground" data-testid="task-expense-decision-reason">
                                <span className="text-muted-foreground">{labels.expenseReason}: </span>{expenseDecisionReason(item)}
                              </p>
                            ) : null}
                          </div>
                          <div className="flex shrink-0 flex-wrap items-center gap-2">
                          <span className="money mr-1 text-sm font-semibold text-foreground">{expenseMoney(item.amount_gross, item.currency)}</span>
                          {item.status === "pending_review" && item.submitted_by.id === user?.id && !detail.item.archived_at ? (
                            <Button type="button" size="icon-sm" variant="outline" className="size-8 pointer-coarse:size-10" aria-label={labels.correctExpense} title={labels.correctExpense} disabled={expenseLoading || submittingExpense || !expenseSubject} onClick={() => { setCorrectingExpense(item); setExpenseDialogOpen(true); }}><Pencil /></Button>
                          ) : null}
                          {item.receipt ? (
                            <Button
                              type="button"
                              size="sm"
                              variant="outline"
                              className="h-8 shrink-0"
                              onClick={() => void downloadLinkedExpenseReceipt(item)}
                            >
                              <ReceiptText />
                              {labels.downloadReceipt}
                            </Button>
                          ) : (
                            <Badge variant="secondary" className="w-fit rounded-full text-[10px]">{labels.noReceipt}</Badge>
                          )}
                          </div>
                        </article>
                        );
                      })}
                      {expenseTotals.length > 0 ? (
                        <div className="flex items-baseline justify-between gap-3 px-3.5 py-2.5 text-sm font-medium text-foreground" data-testid="task-expense-total">
                          <span>{workLogLabels.total}</span>
                          <span className="money text-right">{expenseTotals.map((total) => formatMoneyAmount(total.minor / 100, total.currency)).join(" · ")}</span>
                        </div>
                      ) : null}
                    </div>
                  )}
                </TaskDetailSection>
              ) : null}

              {!isConcierge && childTasks.length === 0 && childActions ? (
                <section className="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-card px-3 py-2" data-testid="task-children-empty">
                  <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
                    <h3><SectionHeading icon={GitBranch}>{labels.children}</SectionHeading></h3>
                    <span className="text-xs text-muted-foreground">{labels.emptyChildren}</span>
                  </div>
                  <div className="flex flex-wrap items-center gap-2">{childActions}</div>
                </section>
              ) : null}

              <ConciergeTaskAttachments
                taskId={detail.item.id}
                lang={lang}
                canModify={canModify && !detail.item.archived_at}
                canUpload={canAttachToConciergeTask(detail.item, user?.id, user?.role) && !detail.item.archived_at}
                currentUserId={user?.id ?? null}
              />

            <div className={cn("grid items-start gap-3", showChecklist && "lg:grid-cols-2")}>
              {showChecklist ? <TaskDetailSection icon={ListChecks} title={labels.checklist} action={<Badge variant="secondary" className="rounded-full">{detail.item.checklist_completed}/{detail.item.checklist_total}</Badge>}>
                <div className="divide-y divide-border/60">
                  {detail.checklist.length === 0 ? <p className="px-3 py-3 text-center text-xs text-muted-foreground">{labels.emptyChecklist}</p> : detail.checklist.map((item) => (
                    <div key={item.id} className="flex items-start gap-1.5 px-3 py-2 text-sm">
                      <Button
                        type="button"
                        size="icon-sm"
                        variant="ghost"
                        className="-ml-1.5 size-7 shrink-0 rounded-full"
                        disabled={busy || !canCollaborate || Boolean(detail.item.archived_at)}
                        aria-label={item.label}
                        aria-pressed={item.is_completed}
                        onClick={() => void toggleChecklist(item)}
                      >
                        {item.is_completed ? <Check className="size-4 text-emerald-600" /> : <Circle className="size-4 text-muted-foreground" />}
                      </Button>
                      {editingChecklistId === item.id ? (
                        <div className="flex min-w-0 flex-1 gap-1.5">
                          <Input
                            autoFocus
                            className="h-8 min-w-0"
                            value={checklistDraft}
                            maxLength={500}
                            onChange={(event) => setChecklistDraft(event.target.value)}
                            onKeyDown={(event) => {
                              if (event.key === "Enter") {
                                event.preventDefault();
                                void updateChecklistItem(item);
                              }
                              if (event.key === "Escape") {
                                setEditingChecklistId(null);
                                setChecklistDraft("");
                              }
                            }}
                          />
                          <Button type="button" size="icon-sm" className="size-8" disabled={busy || !checklistDirty || !checklistDraft.trim()} aria-label={labels.save} onClick={() => void updateChecklistItem(item)}><Save /></Button>
                          <Button type="button" size="icon-sm" variant="ghost" className="size-8" aria-label={labels.cancelEdit} onClick={() => { setEditingChecklistId(null); setChecklistDraft(""); }}><X /></Button>
                        </div>
                      ) : (
                        <>
                          <span className="min-w-0 flex-1 pt-0.5">
                            <span className={cn("block break-words", item.is_completed && "text-muted-foreground line-through")}>{item.label}</span>
                            <time className="mt-0.5 block text-[10px] font-normal text-muted-foreground">{dateTime(item.created_at)}</time>
                          </span>
                          {canCollaborate && !detail.item.archived_at && canEditConciergeChecklistItem(detail.item, item, user?.id, user?.role) ? (
                            <div className="flex shrink-0 items-center gap-0.5">
                              <Button type="button" size="icon-sm" variant="ghost" className="size-7" aria-label={labels.edit} onClick={() => { setEditingChecklistId(item.id); setChecklistDraft(item.label); }}><Pencil /></Button>
                              <Button type="button" size="icon-sm" variant="ghost" className="size-7 text-destructive hover:text-destructive" aria-label={labels.delete} onClick={() => setPendingChildDelete({ kind: "checklist", id: item.id })}><Trash2 /></Button>
                            </div>
                          ) : null}
                        </>
                      )}
                    </div>
                  ))}
                  {canCollaborate && !detail.item.archived_at ? <div className="flex gap-1.5 p-2.5"><Input className="h-8" value={checklistLabel} maxLength={500} placeholder={labels.checklistPlaceholder} onChange={(event) => setChecklistLabel(event.target.value)} onKeyDown={(event) => { if (event.key === "Enter") { event.preventDefault(); void addChecklistItem(); } }} /><Button type="button" size="icon-sm" className="size-8" disabled={busy || !checklistLabel.trim()} aria-label={labels.addChecklist} onClick={() => void addChecklistItem()}><Plus /></Button></div> : null}
                </div>
              </TaskDetailSection> : null}

              <TaskDetailSection icon={MessagesSquare} title={labels.comments} action={<Badge variant="secondary" className="rounded-full">{detail.comments.length}</Badge>}>
                <div className="divide-y divide-border/60">
                  {detail.comments.length === 0 ? <p className="px-3 py-3 text-center text-xs text-muted-foreground">{labels.emptyComments}</p> : detail.comments.map((item) => (
                    <article key={item.id} className="px-3 py-2">
                      <div className="flex items-start justify-between gap-2 text-[10px] text-muted-foreground">
                        <div className="min-w-0"><strong className="text-foreground">{item.created_by_name}</strong>{item.edited_at ? <span className="ml-1.5">· {labels.edited}</span> : null}</div>
                        <div className="flex shrink-0 items-center gap-0.5">
                          <time className="mr-1 pt-1.5">{dateTime(item.created_at)}</time>
                          {item.created_by === user?.id && !detail.item.archived_at ? (
                            <>
                              <Button type="button" size="icon-sm" variant="ghost" className="size-7" aria-label={labels.edit} onClick={() => { setEditingCommentId(item.id); setCommentDraft(item.body); }}><Pencil /></Button>
                              <Button type="button" size="icon-sm" variant="ghost" className="size-7 text-destructive hover:text-destructive" aria-label={labels.delete} onClick={() => setPendingChildDelete({ kind: "comment", id: item.id })}><Trash2 /></Button>
                            </>
                          ) : null}
                        </div>
                      </div>
                      {editingCommentId === item.id ? (
                        <div className="mt-2 space-y-2">
                          <textarea autoFocus className="min-h-24 w-full rounded-md border border-input bg-field px-3 py-2 text-base lg:text-sm pointer-coarse:text-base outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/30" value={commentDraft} maxLength={4000} onChange={(event) => setCommentDraft(event.target.value)} />
                          <div className="flex justify-end gap-2">
                            <Button type="button" size="sm" variant="outline" onClick={() => { setEditingCommentId(null); setCommentDraft(""); }}><X />{labels.cancelEdit}</Button>
                            <Button type="button" size="sm" disabled={busy || !commentDirty || !commentDraft.trim()} onClick={() => void updateCommentItem(item)}>{busy ? <LoaderCircle className="animate-spin" /> : <Save />}{labels.save}</Button>
                          </div>
                        </div>
                      ) : <p className="mt-1 whitespace-pre-wrap break-words text-sm leading-snug">{item.body}</p>}
                    </article>
                  ))}
                  {canCollaborate && !detail.item.archived_at ? <div className="space-y-1.5 p-2.5"><textarea className="min-h-16 w-full rounded-md border border-input bg-field px-3 py-2 text-base lg:text-sm pointer-coarse:text-base outline-none placeholder:font-normal focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/30" value={comment} maxLength={4000} placeholder={labels.commentPlaceholder} onChange={(event) => setComment(event.target.value)} /><div className="flex justify-end"><Button type="button" size="sm" className="h-8 px-3" disabled={busy || !comment.trim()} onClick={() => void addComment()}>{busy ? <LoaderCircle className="animate-spin" /> : <MessageSquareText />}{labels.addComment}</Button></div></div> : null}
                </div>
              </TaskDetailSection>
            </div>

            <details className="group overflow-hidden rounded-lg bg-card">
              <summary className="flex min-w-0 cursor-pointer list-none items-center justify-between gap-2 px-3 py-2 transition-colors hover:bg-muted/35 [&::-webkit-details-marker]:hidden">
                <span className="flex min-w-0 items-center gap-2">
                  <SectionHeading icon={History}>{labels.history}</SectionHeading>
                  <Badge variant="secondary" className="rounded-full">{historyEvents.length}</Badge>
                </span>
                <ChevronDown className="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180" />
              </summary>
              <div className="divide-y divide-border/60 border-t border-border/70">
                {historyEvents.length === 0 ? <p className="px-3 py-3 text-center text-xs text-muted-foreground">{labels.emptyHistory}</p> : historyEvents.map((event) => {
                  const change = conciergeTaskHistoryDetail(event, lang, detail.checklist);
                  return <div key={event.id} className="flex items-start justify-between gap-3 px-3 py-2.5 text-xs"><div className="min-w-0"><p className="font-medium">{labels[event.event_type as keyof typeof labels] ?? conciergeTaskHistoryEventLabel(event.event_type, lang) ?? event.event_type}</p>{change ? <p className="mt-0.5 break-words text-foreground" data-testid="task-history-change">{change}</p> : null}<p className="mt-0.5 text-muted-foreground">{event.actor_name ?? "System"}</p></div><time className="shrink-0 text-muted-foreground">{dateTime(event.created_at)}</time></div>;
                })}
              </div>
            </details>
            </div>
          ) : null}
        </ConciergeDialogBody>
        {canDelete || canMarkNotRequired || statusDirty ? (
          <ConciergeDialogFooter>
            {canDelete ? (
              <Button type="button" size="sm" variant="ghost" className="h-8 text-destructive hover:bg-destructive/10 hover:text-destructive sm:mr-auto" disabled={busy} onClick={() => setDeleteConfirmOpen(true)}>
                <Trash2 />{labels.delete}
              </Button>
            ) : canMarkNotRequired ? (
              <Button type="button" size="sm" variant="ghost" className="h-8 text-muted-foreground sm:mr-auto" disabled={busy || statusDirty} onClick={() => setNotRequiredConfirmOpen(true)}>
                <CircleSlash />{labels.notRequired}
              </Button>
            ) : null}
            {statusDirty ? (
              <>
                <Button
                  type="button"
                  variant="outline"
                  disabled={busy}
                  onClick={() => setPendingStatus(detail?.item.status ?? "")}
                >
                  <X />
                  {labels.cancelStatus}
                </Button>
                <Button type="button" disabled={busy} onClick={() => void changeStatus()}>
                  {busy ? <LoaderCircle className="animate-spin" /> : <Check />}
                  {labels.confirmStatus}
                </Button>
              </>
            ) : null}
          </ConciergeDialogFooter>
        ) : null}
      </DialogContent>
      <DirtyDismissConfirmDialog
        open={open && deleteConfirmOpen}
        title={labels.deleteTitle}
        message={labels.deleteMessage}
        cancelLabel={labels.cancel}
        confirmLabel={labels.delete}
        destructive
        confirmDisabled={busy}
        onCancel={() => setDeleteConfirmOpen(false)}
        onConfirm={() => void deleteTask()}
      />
      <DirtyDismissConfirmDialog
        open={open && notRequiredConfirmOpen}
        title={labels.notRequiredTitle}
        message={labels.notRequiredMessage}
        cancelLabel={labels.cancel}
        confirmLabel={labels.notRequired}
        confirmDisabled={busy}
        onCancel={() => setNotRequiredConfirmOpen(false)}
        onConfirm={() => void markNotRequired()}
      />
      <ParentCloseChoiceDialog
        request={open ? parentCloseRequest : null}
        lang={lang}
        onDone={() => setParentCloseRequest(null)}
        onCancel={() => {
          if (parentCloseRequest && !parentCloseRequest.archive) setPendingStatus("");
          setParentCloseRequest(null);
        }}
      />
      <OpenChecklistCompletionDialog
        request={open ? openChecklistRequest : null}
        lang={lang}
        onDone={() => setOpenChecklistRequest(null)}
        onCancel={() => {
          setPendingStatus("");
          setOpenChecklistRequest(null);
        }}
      />
      <ParentCompletionSuggestionDialog
        suggestion={open ? completionSuggestion : null}
        lang={lang}
        onOpenParent={onOpenRelated}
        onComplete={(parent) => void completeParent(parent)}
        onDone={() => setCompletionSuggestion(null)}
      />
      <DirtyDismissConfirmDialog
        open={open && Boolean(pendingChildDelete)}
        title={pendingChildDelete?.kind === "comment" ? labels.deleteCommentTitle : labels.deleteChecklistTitle}
        message={pendingChildDelete?.kind === "comment" ? labels.deleteCommentMessage : labels.deleteChecklistMessage}
        cancelLabel={labels.cancel}
        confirmLabel={labels.delete}
        destructive
        confirmDisabled={busy}
        onCancel={() => {
          if (!busy) setPendingChildDelete(null);
        }}
        onConfirm={() => void deleteChildItem()}
      />
      </Dialog>
      {detail && canRecordWorkLog ? (
        <TaskWorkLogDialog
          task={detail.item}
          lang={lang}
          open={open && workLogOpen}
          finishing={finishingStatus !== null}
          onOpenChange={(next) => {
            setWorkLogOpen(next);
            if (!next) setFinishingStatus(null);
          }}
          onSaved={(saved) => {
            if (finishingStatus) {
              void applyStatus(finishingStatus, false, saved);
              return;
            }
            void load(true);
            onChanged();
          }}
        />
      ) : null}
      <ConciergeExpenseReceiptDialog
        service={expenseSubject}
        lang={lang}
        open={expenseDialogOpen}
        context={expenseContext}
        expenses={expenseItems}
        loading={expenseLoading}
        error={expenseError}
        submitting={submittingExpense}
        progress={expenseProgress}
        correcting={correctingExpense}
        workDay={isoToBerlinLocalInput(detail?.item.starts_at ?? detail?.item.due_at ?? null)}
        vendorSuggestions={[
          ...(detail?.item.provider_name ? [{
            id: `provider:${detail.item.provider_id ?? detail.item.provider_name}`,
            value: detail.item.provider_name,
            description: labels.provider,
          }] : []),
          ...(detail?.item.external_assignee_name ? [{
            id: `external:${detail.item.external_assignee_name}`,
            value: detail.item.external_assignee_name,
            description: labels.externalAssignee,
          }] : []),
        ]}
        onOpenChange={(nextOpen) => {
          setExpenseDialogOpen(nextOpen);
          // The next receipt is a new one again.
          if (!nextOpen) setCorrectingExpense(null);
          if (!nextOpen) {
            setExpenseProgress(0);
            if (openExpenseOnLoad) onOpenChange(false);
          }
        }}
        onSubmit={submitLinkedExpense}
        onDownload={downloadLinkedExpenseReceipt}
      />
    </>
  );
}
