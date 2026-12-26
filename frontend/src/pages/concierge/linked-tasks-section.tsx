import { SectionHeading } from "@/components/ui/section-heading";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ListTodo,
  CalendarClock,
  Eye,
  LoaderCircle,
  Plus,
  RefreshCw,
} from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { apiFetch, clearApiCache } from "@/lib/api";
import { formatAppDateTime } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { useLang, type Lang } from "@/lib/i18n";
import { useTaskRealtimeRefresh } from "./use-task-realtime";
import { cn } from "@/lib/utils";
import { localizeTaskTitle } from "@/lib/task-labels";
import type { PatientSummary } from "@/pages/patients/model/list-model";
import { ConciergeTaskDetailDialog } from "./task-detail-dialog";

import {
  assignableConciergeTaskUsers,
  conciergeTaskCode,
  conciergeTaskErrorMessage,
  conciergeTaskServiceTypeLabel,
  filterConciergeTaskAssignees,
  isConciergeTaskActive,
  isConciergeTaskOverdue,
  type ConciergeAssignee,
  type ConciergeProvider,
  type ConciergeTask,
} from "./model";
import {
  ConciergeTaskEventDialog,
  type ConciergeTaskPatientOption,
  type SaveConciergeOperationalItemInput,
} from "./task-event-dialog";

export const OPEN_PATIENT_TASK_CREATOR_EVENT = "gmed:open-patient-task-creator";

const copy = {
  de: {
    title: "Verknüpfte Aufgaben",
    open: "Offene Aufgaben",
    create: "Aufgabe erstellen",
    task: "Aufgabe",
    status: "Status",
    assignee: "Zuständig",
    due: "Termin",
    noDate: "Ohne Termin",
    empty: "Mit diesem Profil sind noch keine Aufgaben verknüpft.",
    loadFailed: "Die verknüpften Aufgaben konnten nicht geladen werden.",
    createFailed: "Die Aufgabe konnte nicht erstellt werden.",
    retry: "Erneut laden",
    openTask: "Aufgabe öffnen",
    open_status: "Offen",
    in_progress: "In Arbeit",
    on_hold: "Pausiert",
    review: "Zur Prüfung",
    completed: "Erledigt",
    cancelled: "Storniert",
    task_kind: "Aufgabe",
    event_kind: "Termin",
    overdue: "Überfällig",
    current: "Aktuell",
    archive: "Archiv",
  },
  ru: {
    title: "Связанные задачи",
    open: "Открытых задач",
    create: "Создать задачу",
    task: "Задача",
    status: "Статус",
    assignee: "Исполнитель",
    due: "Срок",
    noDate: "Без срока",
    empty: "К этому профилю пока не привязано ни одной задачи.",
    loadFailed: "Не удалось загрузить связанные задачи.",
    createFailed: "Не удалось создать задачу.",
    retry: "Повторить",
    openTask: "Открыть задачу",
    open_status: "Открыто",
    in_progress: "В работе",
    on_hold: "На паузе",
    review: "На проверке",
    completed: "Выполнено",
    cancelled: "Отменено",
    task_kind: "Задача",
    event_kind: "Событие",
    overdue: "Просрочено",
    current: "Текущие",
    archive: "Архив",
  },
} as const satisfies Record<Lang, Record<string, string>>;

export function linkedTaskCreateErrorMessage(error: unknown, lang: Lang) {
  return conciergeTaskErrorMessage(error, lang, copy[lang].createFailed);
}

export function linkedTaskOpenCount(tasks: ConciergeTask[]) {
  return tasks.filter(isConciergeTaskActive).length;
}

export function linkedTasksRequestPath({
  patientId,
  providerId,
  leadId,
  orderId,
}: {
  patientId?: string;
  providerId?: string;
  leadId?: string;
  orderId?: string;
}) {
  const params = new URLSearchParams({ archive: "all" });
  if (patientId) params.set("patient_id", patientId);
  if (orderId) params.set("order_id", orderId);
  if (providerId) params.set("provider_id", providerId);
  if (leadId) params.set("lead_id", leadId);
  return `/concierge-operational-items?${params.toString()}`;
}

function scheduledAt(task: ConciergeTask) {
  return task.kind === "event" ? task.starts_at : task.due_at;
}

function sortedLinkedTasks(tasks: ConciergeTask[]) {
  return [...tasks].sort((left, right) => {
    const activeDelta = Number(isConciergeTaskActive(right)) - Number(isConciergeTaskActive(left));
    if (activeDelta !== 0) return activeDelta;
    const leftAt = scheduledAt(left) ?? left.created_at;
    const rightAt = scheduledAt(right) ?? right.created_at;
    return leftAt.localeCompare(rightAt);
  });
}

function statusTone(status: string) {
  if (status === "completed") return "border-emerald-200 bg-emerald-50 text-emerald-700";
  if (status === "cancelled") return "border-slate-200 bg-slate-50 text-slate-600";
  if (status === "in_progress") return "border-sky-200 bg-sky-50 text-sky-700";
  if (status === "review") return "border-amber-200 bg-amber-50 text-amber-700";
  return "border-amber-200 bg-amber-50 text-amber-700";
}

function taskStatusLabel(status: string, lang: Lang) {
  const labels = copy[lang];
  if (status === "open") return labels.open_status;
  if (status === "in_progress") return labels.in_progress;
  if (status === "review") return labels.review;
  if (status === "on_hold") return labels.on_hold;
  if (status === "completed") return labels.completed;
  if (status === "cancelled") return labels.cancelled;
  return status;
}

function taskDateLabel(task: ConciergeTask, fallback: string) {
  const value = scheduledAt(task);
  if (!value) return fallback;
  return formatAppDateTime(value) || fallback;
}

export function LinkedTasksSection({
  patientId,
  patientName,
  providerId,
  leadId,
  className,
  readOnly = false,
  orderId,
  ownOnly = false,
  heading,
  emptyText,
  openTaskId,
  onOpenTaskHandled,
  onTaskChanged,
}: {
  patientId?: string;
  patientName?: string;
  providerId?: string;
  leadId?: string;
  className?: string;
  readOnly?: boolean;
  /** Only this order's tasks; a task created here belongs to the order. */
  orderId?: string;
  /** Only the tasks the viewer does or handed out, with what was done. */
  ownOnly?: boolean;
  heading?: string;
  emptyText?: string;
  /** Opens this task's card, e.g. from a receipt shown next to the list. */
  openTaskId?: string | null;
  onOpenTaskHandled?: () => void;
  /** Something was changed in an opened card, a receipt added there included. */
  onTaskChanged?: () => void;
}) {
  const { lang } = useLang();
  const { user } = useAuth();
  const labels = copy[lang];
  const [tasks, setTasks] = useState<ConciergeTask[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [version, setVersion] = useState(0);
  const [view, setView] = useState<"current" | "archive">("current");
  const [createOpen, setCreateOpen] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [createError, setCreateError] = useState("");
  const [assignees, setAssignees] = useState<ConciergeAssignee[]>([]);
  const [patients, setPatients] = useState<ConciergeTaskPatientOption[]>([]);
  const [providers, setProviders] = useState<ConciergeProvider[]>([]);
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null);
  const createRequestIdRef = useRef<string | null>(null);
  const requestPath = useMemo(
    () => linkedTasksRequestPath({ patientId, providerId, leadId, orderId }),
    [leadId, orderId, patientId, providerId],
  );

  useEffect(() => {
    if (!openTaskId) return;
    setSelectedTaskId(openTaskId);
    onOpenTaskHandled?.();
  }, [onOpenTaskHandled, openTaskId]);

  const refresh = useCallback(() => setVersion((current) => current + 1), []);
  useTaskRealtimeRefresh(refresh, { busy: submitting || loading });

  const openContextTaskCreator = useCallback(() => {
    if (readOnly || (!patientId && !providerId && !leadId)) return;
    createRequestIdRef.current = crypto.randomUUID();
    setCreateError("");
    setCreateOpen(true);
  }, [leadId, patientId, providerId, readOnly]);

  useEffect(() => {
    if (!patientId) return;
    const handleOpen = (event: Event) => {
      const requestedPatientId = (event as CustomEvent<{ patientId?: string }>).detail?.patientId;
      if (requestedPatientId === patientId) openContextTaskCreator();
    };
    window.addEventListener(OPEN_PATIENT_TASK_CREATOR_EVENT, handleOpen);
    return () => window.removeEventListener(OPEN_PATIENT_TASK_CREATOR_EVENT, handleOpen);
  }, [openContextTaskCreator, patientId]);

  useEffect(() => {
    if (!createOpen || (!patientId && !providerId && !leadId)) return;
    let cancelled = false;
    void Promise.all([
      apiFetch<ConciergeAssignee[]>("/concierge-operational-items/assignees", { cacheTtlMs: 30_000 })
        .then(filterConciergeTaskAssignees)
        .catch(() => user ? [{ id: user.id, name: user.name, email: user.email, role: user.role, is_active: true }] : []),
      apiFetch<ConciergeProvider[]>("/providers?active_only=true", { cacheTtlMs: 30_000 }).catch(() => []),
      apiFetch<PatientSummary[]>("/patients?active_only=true", { cacheTtlMs: 30_000 }).catch(() => []),
    ]).then(([userRows, providerRows, patientRows]) => {
      if (cancelled) return;
      setAssignees(assignableConciergeTaskUsers(userRows, user?.id, user?.role));
      setProviders([...providerRows].sort((left, right) => left.name.localeCompare(right.name)));
      setPatients(patientRows.map((patient) => ({
        id: patient.id,
        name: [patient.first_name, patient.last_name].filter(Boolean).join(" ") || patient.patient_id,
      })).sort((left, right) => left.name.localeCompare(right.name)));
    });
    return () => { cancelled = true; };
  }, [createOpen, leadId, patientId, providerId, user]);

  async function createContextTask(input: SaveConciergeOperationalItemInput): Promise<ConciergeTask> {
    if ((!patientId && !providerId && !leadId) || submitting) throw new Error(labels.loadFailed);
    setSubmitting(true);
    setCreateError("");
    try {
      const { status: _status, ...fields } = input;
      void _status;
      const requestId = createRequestIdRef.current ?? crypto.randomUUID();
      createRequestIdRef.current = requestId;
      const saved = await apiFetch<ConciergeTask>("/concierge-operational-items", {
        method: "POST",
        body: JSON.stringify({
          ...fields,
          patient_id: patientId ?? fields.patient_id,
          provider_id: providerId ?? fields.provider_id,
          lead_id: leadId ?? null,
          ...(orderId ? { order_id: orderId } : {}),
          request_id: requestId,
        }),
      });
      clearApiCache("/concierge-operational-items");
      refresh();
      return saved;
    } catch (saveError) {
      setCreateError(linkedTaskCreateErrorMessage(saveError, lang));
      throw saveError;
    } finally {
      setSubmitting(false);
    }
  }

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError("");
    void apiFetch<ConciergeTask[]>(requestPath, {
      cacheTtlMs: 10_000,
      forceFresh: version > 0,
    })
      .then((rows) => {
        if (!cancelled) setTasks(rows);
      })
      .catch(() => {
        if (!cancelled) setError(labels.loadFailed);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [labels.loadFailed, requestPath, version]);

  const own = useMemo(
    () => (ownOnly ? tasks.filter((task) => task.assigned_to === user?.id || task.assigned_by === user?.id) : tasks),
    [ownOnly, tasks, user?.id],
  );
  const archivedCount = own.filter((task) => task.archived_at).length;
  const archiveShown = view === "archive" && archivedCount > 0;
  const rows = useMemo(
    () => sortedLinkedTasks(own.filter((task) => Boolean(task.archived_at) === archiveShown)),
    [archiveShown, own],
  );
  const openCount = linkedTaskOpenCount(own.filter((task) => !task.archived_at));
  const title = heading ?? labels.title;
  return (
    <section
      className={cn("overflow-hidden rounded-lg bg-card", className)}
      data-testid="linked-tasks-section"
    >
      <div className="flex flex-col gap-2 border-b border-border/70 bg-card px-3 py-2 sm:flex-row sm:items-center sm:justify-between">
        <div className="flex min-w-0 items-center gap-2">

          <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
            <h3 className="text-sm font-semibold tracking-tight text-foreground"><SectionHeading icon={ListTodo}>{title}</SectionHeading></h3>
            <p className="rounded-full border border-border bg-muted/25 px-2 py-0.5 text-xs text-muted-foreground">
              {loading ? (
                <span className="inline-flex items-center gap-1.5">
                  <LoaderCircle className="size-3 animate-spin" />
                  {labels.open}: …
                </span>
              ) : (
                <span className="font-medium text-foreground">
                  {labels.open}: {openCount}
                </span>
              )}
            </p>
            {archivedCount > 0 ? (
              <div role="group" aria-label={title} className="flex gap-1" data-testid="linked-tasks-view">
                {(["current", "archive"] as const).map((value) => (
                  <Button key={value} type="button" size="sm" variant="ghost" data-workspace-tab className="h-7 rounded-md px-2 text-xs pointer-coarse:h-10" aria-pressed={archiveShown === (value === "archive")} onClick={() => setView(value)}>
                    {value === "archive" ? `${labels.archive} ${archivedCount}` : labels.current}
                  </Button>
                ))}
              </div>
            ) : null}
          </div>
        </div>
        {readOnly ? null : (
          <Button
            type="button"
            size="sm"
            className="h-8 self-start rounded-lg sm:self-auto"
            onClick={openContextTaskCreator}
          >
            <Plus className="size-3.5" />
            {labels.create}
          </Button>
        )}
      </div>

      {error ? (
        <div role="alert" className="flex flex-wrap items-center justify-between gap-2 px-3 py-3 text-sm text-destructive">
          <span>{error}</span>
          <Button type="button" size="sm" variant="outline" className="h-8" onClick={refresh}>
            <RefreshCw className="size-3.5" />
            {labels.retry}
          </Button>
        </div>
      ) : loading ? (
        <div className="flex min-h-16 items-center justify-center text-sm text-muted-foreground">
          <LoaderCircle className="mr-2 size-4 animate-spin" />
          {title}
        </div>
      ) : rows.length === 0 ? (
        <p className="px-3 py-3 text-sm text-muted-foreground">{emptyText ?? labels.empty}</p>
      ) : (
        <div role="list" aria-label={title}>
          <div className="hidden grid-cols-[minmax(0,1fr)_8rem_minmax(8rem,0.42fr)_10rem_2rem] gap-3 border-b border-border/60 px-3 py-1.5 text-[11px] font-medium text-muted-foreground md:grid">
            <span>{labels.task}</span>
            <span>{labels.status}</span>
            <span>{labels.assignee}</span>
            <span>{labels.due}</span>
            <span />
          </div>
          {rows.map((task) => (
            <button
              key={task.id}
              type="button"
              role="listitem"
              aria-label={`${labels.openTask}: ${localizeTaskTitle(task.title, lang)}`}
              className="group grid w-full min-w-0 gap-2 border-b border-border/60 px-3 py-2 text-left transition-colors last:border-b-0 hover:bg-muted/40 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring md:grid-cols-[minmax(0,1fr)_8rem_minmax(8rem,0.42fr)_10rem_2rem] md:items-center md:gap-3"
              onClick={() => setSelectedTaskId(task.id)}
            >
              <div className="min-w-0">
                <div className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-0.5 md:flex-nowrap">
                  <span className="shrink-0 font-mono text-[10px] font-medium text-muted-foreground">{conciergeTaskCode(task)}</span>
                  <p className="min-w-0 max-w-full truncate text-sm font-semibold text-foreground md:flex-1" title={localizeTaskTitle(task.title, lang)}>{localizeTaskTitle(task.title, lang)}</p>
                  <span className="text-xs text-muted-foreground">{task.kind === "event" ? labels.event_kind : labels.task_kind}</span>
                </div>
                {ownOnly && (task.service_type || task.work_summary) ? (
                  <p className="mt-0.5 break-words text-xs text-muted-foreground" data-testid={`linked-task-work-${task.id}`}>
                    {[
                      task.service_type ? conciergeTaskServiceTypeLabel(task.service_type, lang) : "",
                      task.work_summary ?? "",
                    ].filter(Boolean).join(" · ")}
                  </p>
                ) : null}
              </div>
              <div>
                <Badge variant="outline" className={cn("rounded-full text-[10px]", statusTone(task.status))}>
                  {taskStatusLabel(task.status, lang)}
                </Badge>
              </div>
              <span className="truncate text-xs text-muted-foreground">{task.assigned_to_name || "—"}</span>
              {isConciergeTaskOverdue(task, new Date()) ? (
                <span
                  data-testid={`linked-task-overdue-${task.id}`}
                  className="inline-flex flex-wrap items-center gap-1.5 text-xs font-medium text-rose-700"
                  title={labels.overdue}
                >
                  <CalendarClock className="size-3.5 shrink-0" />
                  {taskDateLabel(task, labels.noDate)}
                  <Badge variant="outline" className="rounded-full border-rose-200 bg-rose-50 text-[10px] text-rose-700">
                    {labels.overdue}
                  </Badge>
                </span>
              ) : (
                <span className="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
                  <CalendarClock className="size-3.5 shrink-0" />
                  {taskDateLabel(task, labels.noDate)}
                </span>
              )}
              <Eye className="hidden size-4 text-muted-foreground group-hover:text-foreground md:block" />
            </button>
          ))}
        </div>
      )}
      {!readOnly && (patientId || providerId) ? (
        <ConciergeTaskEventDialog
          item={null}
          services={[]}
          assignees={assignees}
          currentUserId={user?.id ?? null}
          canAssign={assignees.length > 1}
          showServiceLink={false}
          patients={patientId && !patients.some((patient) => patient.id === patientId)
            ? [{ id: patientId, name: patientName || patientId }, ...patients]
            : patients}
          providers={providers}
          initialPatientId={patientId}
          initialProviderId={providerId}
          lang={lang}
          open={createOpen}
          submitting={submitting}
          error={createError}
          onOpenChange={(open) => {
            setCreateOpen(open);
            if (!open) createRequestIdRef.current = null;
          }}
          onSave={createContextTask}
        />
      ) : null}
      <ConciergeTaskDetailDialog
        taskId={selectedTaskId}
        relatedTasks={rows}
        onOpenRelated={(task) => setSelectedTaskId(task.id)}
        lang={lang}
        open={Boolean(selectedTaskId)}
        onOpenChange={(open) => {
          if (!open) setSelectedTaskId(null);
        }}
        onChanged={() => {
          refresh();
          onTaskChanged?.();
        }}
      />
    </section>
  );
}
