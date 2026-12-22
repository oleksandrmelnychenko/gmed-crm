import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { Gauge, LoaderCircle, Plus, RefreshCw, Wallet } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent } from "@/components/ui/dialog";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { PageHeader } from "@/components/ui-shell";
import { ApiRequestError, apiFetch, clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import { useLang, type Lang } from "@/lib/i18n";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { OwnInterpreterBookingsPanel } from "@/pages/appointments/ui/sections/own-bookings-panel";
import { useTaskRealtimeRefresh } from "./use-task-realtime";

import {
  assignableConciergeTaskUsers,
  availableConciergeTaskStatuses,
  canChangeConciergeTaskStatus,
  canDeleteConciergeTask,
  canModifyConciergeTask,
  conciergeOperationalItemsListPath,
  conciergeTaskErrorMessage,
  isConciergeTaskStaleError,
  conciergeTasksVisibleToActor,
  filterConciergeTaskAssignees,
  type ConciergeAssignee,
  type ConciergeProvider,
  type ConciergeService,
  type ConciergeTask,
  type ConciergeTaskFilters,
  type ConciergeTaskStatus,
} from "./model";
import { TaskWorkLogDialog } from "./task-work-log-dialog";
import { needsWorkReport } from "./task-work-log-model";
import { ConciergeTaskDetailDialog } from "./task-detail-dialog";
import {
  ConciergeTaskEventDialog,
  type SaveConciergeOperationalItemInput,
} from "./task-event-dialog";
import { ConciergeTaskManager } from "./task-manager";
import { ConciergeDialogBody, ConciergeDialogHeader, conciergeDialogContentClassName } from "./dialog-layout";
import { MyExpensesPanel } from "./my-expenses-panel";
import { ConciergeWorkReportDialog } from "./work-report-dialog";
import { QuickExpenseDialog } from "./quick-expense-dialog";
import { openSubtaskCount } from "./task-workflow";
import {
  closeOpenSubtasks,
  skippedSubtasksNotice,
  subtaskCloseStatus,
  completableParentAfterChild,
  completeParentTask,
  ParentCloseChoiceDialog,
  ParentCompletionSuggestionDialog,
  needsOpenChecklistConfirmation,
  OpenChecklistCompletionDialog,
  type OpenChecklistRequest,
  type ParentCloseRequest,
  type ParentCompletionSuggestion,
} from "./subtask-flow";
import type { PatientSummary } from "@/pages/patients/model/list-model";
import type { ConciergeTaskPatientOption } from "./task-event-dialog";

type TaskProjectOption = { id: string; name: string; status: string; created_by?: string };

const copy = {
  de: {
    title: "Arbeitszentrale",
    subtitle: "Aufgaben, Termine und Ausgaben in einem gemeinsamen Arbeitsbereich",
    newTask: "Aufgabe / Termin",
    refresh: "Aktualisieren",
    loading: "Aufgabenmanager wird geladen",
    loadFailed: "Der Aufgabenmanager konnte nicht geladen werden.",
    updateFailed: "Die Aufgabe konnte nicht aktualisiert werden.",
    statusConflict: "Die Aufgabe wurde inzwischen geändert. Die Liste wird aktualisiert; versuchen Sie es erneut.",
    deleteTitle: "Aufgabe löschen?",
    deleteMessage: "Die Aufgabe wird aus dem Aufgabenmanager entfernt.",
    delete: "Löschen",
    cancel: "Abbrechen",
    deleteFailed: "Die Aufgabe konnte nicht gelöscht werden.",
    retry: "Erneut laden",
    archiveFailed: "Die Aufgabe konnte nicht archiviert werden.",
    restoreFailed: "Die Aufgabe konnte nicht wiederhergestellt werden.",
  },
  ru: {
    title: "Рабочий центр",
    subtitle: "Задачи, события и расходы в едином рабочем пространстве",
    newTask: "Задача / событие",
    refresh: "Обновить",
    loading: "Загрузка менеджера задач",
    loadFailed: "Не удалось загрузить менеджер задач.",
    updateFailed: "Не удалось обновить задачу.",
    statusConflict: "Задача уже изменена. Обновляем список; повторите действие.",
    deleteTitle: "Удалить задачу?",
    deleteMessage: "Задача исчезнет из менеджера задач.",
    delete: "Удалить",
    cancel: "Отмена",
    deleteFailed: "Не удалось удалить задачу.",
    retry: "Повторить",
    archiveFailed: "Не удалось переместить задачу в архив.",
    restoreFailed: "Не удалось восстановить задачу из архива.",
  },
} as const satisfies Record<Lang, Record<string, string>>;

export function ConciergeTaskManagerPage() {
  const { lang } = useLang();
  const { user } = useAuth();
  const { staffGo } = useStaffNavigate();
  const [searchParams, setSearchParams] = useSearchParams();
  const isConcierge = user?.role === "concierge";
  // Hours and kilometres: the concierge reads his own, the CEO and the assistant read all.
  const canReadWorkReport = isConcierge || user?.role === "ceo" || user?.role === "ceo_assistant";
  const [workReportOpen, setWorkReportOpen] = useState(false);
  const [quickExpenseOpen, setQuickExpenseOpen] = useState(false);
  const [myExpensesOpen, setMyExpensesOpen] = useState(false);
  const labels = copy[lang];
  const [tasks, setTasks] = useState<ConciergeTask[]>([]);
  const [assignees, setAssignees] = useState<ConciergeAssignee[]>([]);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [error, setError] = useState("");
  const [ruleRefusal, setRuleRefusal] = useState("");
  const [version, setVersion] = useState(0);
  const [updatingTaskId, setUpdatingTaskId] = useState<string | null>(null);
  const [deletingTaskId, setDeletingTaskId] = useState<string | null>(null);
  const [archivingTaskId, setArchivingTaskId] = useState<string | null>(null);
  const [pendingDeleteTask, setPendingDeleteTask] = useState<ConciergeTask | null>(null);
  const [parentCloseRequest, setParentCloseRequest] = useState<ParentCloseRequest | null>(null);
  const [openChecklistRequest, setOpenChecklistRequest] = useState<OpenChecklistRequest | null>(null);
  const [completionSuggestion, setCompletionSuggestion] = useState<ParentCompletionSuggestion | null>(null);
  const [reportRequest, setReportRequest] = useState<{ task: ConciergeTask; status: string } | null>(null);
  const [taskDialogOpen, setTaskDialogOpen] = useState(false);
  const [editingTask, setEditingTask] = useState<ConciergeTask | null>(null);
  const [parentTask, setParentTask] = useState<ConciergeTask | null>(null);
  const [initialKind, setInitialKind] = useState<"task" | "event">("task");
  const [submittingTask, setSubmittingTask] = useState(false);
  const [taskError, setTaskError] = useState("");
  const [patients, setPatients] = useState<ConciergeTaskPatientOption[]>([]);
  const [providers, setProviders] = useState<ConciergeProvider[]>([]);
  const [services, setServices] = useState<ConciergeService[]>([]);
  const [projects, setProjects] = useState<TaskProjectOption[]>([]);
  const [initialTaskDate, setInitialTaskDate] = useState<Date | null>(null);
  const [detailTaskId, setDetailTaskId] = useState<string | null>(() => searchParams.get("task"));
  const [detailExpenseRequested, setDetailExpenseRequested] = useState(false);
  const hasLoadedRef = useRef(false);
  const createTaskRequestIdRef = useRef<string | null>(null);
  const taskParam = searchParams.get("task");
  const orderParam = searchParams.get("order");
  const leadParam = searchParams.get("lead");
  const timingParamRaw = searchParams.get("timing");
  const timingParam: ConciergeTaskFilters["timing"] | undefined =
    timingParamRaw === "overdue" ||
    timingParamRaw === "today" ||
    timingParamRaw === "upcoming" ||
    timingParamRaw === "all"
      ? timingParamRaw
      : undefined;
  const now = useMemo(() => new Date(), [tasks, version]);
  const isPersonalConcierge = user?.role === "concierge" || user?.role === "interpreter";
  const taskListPath = useMemo(() => {
    let path = conciergeOperationalItemsListPath(user?.id, user?.role, "all");
    if (orderParam) {
      path += `${path.includes("?") ? "&" : "?"}order_id=${encodeURIComponent(orderParam)}`;
    }
    if (leadParam) {
      path += `${path.includes("?") ? "&" : "?"}lead_id=${encodeURIComponent(leadParam)}`;
    }
    return path;
  }, [leadParam, orderParam, user?.id, user?.role]);

  const requestRefresh = useCallback(() => {
    clearApiCache("/concierge-operational-items");
    clearApiCache("/concierge-operational-items/assignees");
    clearApiCache("/patients");
    clearApiCache("/providers");
    clearApiCache("/concierge-services");
    clearApiCache("/projects");
    setVersion((current) => current + 1);
  }, []);

  useTaskRealtimeRefresh(requestRefresh, { busy: submittingTask || refreshing || Boolean(updatingTaskId) });

  useEffect(() => {
    setDetailTaskId(taskParam);
  }, [taskParam]);

  useEffect(() => {
    let active = true;

    async function load() {
      setRefreshing(true);
      if (!hasLoadedRef.current) setLoading(true);
      setError("");
      try {
        const [taskRows, assigneeRows, patientRows, providerRows, serviceRows, projectRows] = await Promise.all([
          apiFetch<ConciergeTask[]>(taskListPath, {
            cacheTtlMs: 10_000,
            forceFresh: version > 0,
          }),
          apiFetch<ConciergeAssignee[]>("/concierge-operational-items/assignees", {
            cacheTtlMs: 30_000,
            forceFresh: version > 0,
          })
            .then(filterConciergeTaskAssignees)
            .catch(() => user ? [{
              id: user.id,
              name: user.name,
              email: user.email,
              role: user.role,
              is_active: true,
            }] : []),
          hasCapability(user, "patients.view")
            ? apiFetch<PatientSummary[]>("/patients?active_only=true", {
                cacheTtlMs: 30_000,
                forceFresh: version > 0,
              }).catch(() => [])
            : Promise.resolve<PatientSummary[]>([]),
          hasCapability(user, "providers.view")
            ? apiFetch<ConciergeProvider[]>("/providers?active_only=true", {
                cacheTtlMs: 30_000,
                forceFresh: version > 0,
              }).catch(() => [])
            : Promise.resolve<ConciergeProvider[]>([]),
          hasCapability(user, "services.view")
            ? apiFetch<ConciergeService[]>(user?.role === "ceo" ? "/concierge-services" : "/concierge-services?mine_only=true", {
                cacheTtlMs: 30_000,
                forceFresh: version > 0,
              }).catch(() => [])
            : Promise.resolve<ConciergeService[]>([]),
          apiFetch<TaskProjectOption[]>("/projects", {
            cacheTtlMs: 30_000,
            forceFresh: version > 0,
          }).catch(() => []),
        ]);
        if (active) {
          setTasks(conciergeTasksVisibleToActor(taskRows, user?.id, user?.role));
          setAssignees(assignableConciergeTaskUsers(assigneeRows, user?.id, user?.role));
          setPatients(patientRows.map((patient) => ({
            id: patient.id,
            name: [patient.first_name, patient.last_name].filter(Boolean).join(" ") || patient.patient_id,
          })).sort((left, right) => left.name.localeCompare(right.name)));
          setProviders(providerRows.sort((left, right) => left.name.localeCompare(right.name)));
          setServices(serviceRows);
          setProjects(projectRows.filter((project) => !["completed", "cancelled"].includes(project.status)));
        }
      } catch (loadError) {
        if (active) {
          setError(loadError instanceof Error ? loadError.message : labels.loadFailed);
        }
      } finally {
        if (active) {
          hasLoadedRef.current = true;
          setRefreshing(false);
          setLoading(false);
        }
      }
    }

    void load();
    return () => {
      active = false;
    };
  }, [labels.loadFailed, taskListPath, user, version]);

  async function changeTaskStatus(task: ConciergeTask, status: string, checklistConfirmed = false): Promise<string | null> {
    if (updatingTaskId || task.archived_at || !canChangeConciergeTaskStatus(task, user?.id, user?.role)) return labels.updateFailed;
    if (!availableConciergeTaskStatuses(task, user?.id, user?.role).includes(status as ConciergeTaskStatus)) return labels.updateFailed;
    if (!checklistConfirmed && needsOpenChecklistConfirmation(task, status)) {
      setOpenChecklistRequest({ task, run: () => changeTaskStatus(task, status, true) });
      return null;
    }
    const closeStatus = subtaskCloseStatus(status);
    const openChildren = closeStatus ? openSubtaskCount(task, tasks) : 0;
    if (openChildren > 0 && closeStatus) {
      setParentCloseRequest({
        task,
        openCount: openChildren,
        archive: false,
        status: closeStatus,
        run: async (closeChildren) => {
          if (closeChildren && !(await closeChildrenOf(task, closeStatus))) return;
          await applyTaskStatus(task, status);
          if (closeChildren) requestRefresh();
        },
      });
      return null;
    }
    if (isConcierge && needsWorkReport(task, status, user?.id)) {
      setReportRequest({ task, status });
      return null;
    }
    return applyTaskStatus(task, status);
  }

  async function closeChildrenOf(task: ConciergeTask, status: "completed" | "cancelled") {
    try {
      const result = await closeOpenSubtasks(task.id, status);
      const skipped = skippedSubtasksNotice(result, lang);
      if (skipped) setError(skipped);
      return true;
    } catch (closeError) {
      setError(conciergeTaskErrorMessage(closeError, lang, labels.updateFailed));
      return false;
    }
  }

  async function suggestParentCompletion(child: ConciergeTask) {
    const suggestion = await completableParentAfterChild(child, user?.id, user?.role);
    if (suggestion) setCompletionSuggestion(suggestion);
  }

  async function completeParent(parent: ConciergeTask) {
    setError("");
    try {
      const updated = await completeParentTask(parent, user?.id, user?.role);
      setTasks((current) => current.map((item) => item.id === updated.id ? updated : item));
    } catch (completeError) {
      setError(conciergeTaskErrorMessage(completeError, lang, labels.updateFailed));
      requestRefresh();
    }
  }

  async function applyTaskStatus(task: ConciergeTask, status: string): Promise<string | null> {
    setUpdatingTaskId(task.id);
    setError("");
    try {
      const updated = await apiFetch<ConciergeTask>(`/concierge-operational-items/${task.id}/status`, {
        method: "POST",
        body: JSON.stringify({
          expected_updated_at: task.updated_at,
          status,
        }),
      });
      clearApiCache("/concierge-operational-items");
      setTasks((current) => current.map((item) => item.id === updated.id ? updated : item));
      if (status === "completed" && updated.parent_task_id) void suggestParentCompletion(updated);
      return null;
    } catch (updateError) {
      const errorCode =
        updateError instanceof ApiRequestError &&
        updateError.body &&
        typeof updateError.body === "object" &&
        "code" in updateError.body &&
        typeof (updateError.body as { code?: unknown }).code === "string"
          ? (updateError.body as { code: string }).code
          : null;
      const isSemanticConflict = Boolean(errorCode);
      const conflict = updateError instanceof ApiRequestError && updateError.status === 409 && !isSemanticConflict;
      const message = conflict ? labels.statusConflict
        : !(updateError instanceof ApiRequestError) || (updateError.status ?? 500) >= 500 ? labels.updateFailed
          : conciergeTaskErrorMessage(updateError, lang, labels.updateFailed);
      if (conflict) requestRefresh();
      setRuleRefusal(
        !conflict && updateError instanceof ApiRequestError && (updateError.status ?? 500) < 500
          ? message
          : "",
      );
      setError(message);
      return message;
    } finally {
      setUpdatingTaskId(null);
    }
  }

  function openCreateTask(date: Date | null = null) {
    setParentTask(null);
    setInitialKind("task");
    setTaskError("");
    setEditingTask(null);
    createTaskRequestIdRef.current = crypto.randomUUID();
    setInitialTaskDate(date);
    setTaskDialogOpen(true);
  }

  function openEditTask(task: ConciergeTask) {
    if (!canModifyConciergeTask(task, user?.id, user?.role)) return;
    setTaskError("");
    setEditingTask(task);
    setParentTask(tasks.find((parent) => parent.id === task.parent_task_id) ?? null);
    setInitialTaskDate(null);
    setTaskDialogOpen(true);
  }

  useEffect(() => {
    if (loading || searchParams.get("create") !== "1" || taskDialogOpen) return;
    const next = new URLSearchParams(searchParams);
    next.delete("create");
    setSearchParams(next, { replace: true });
    openCreateTask();
  }, [loading, searchParams, setSearchParams, taskDialogOpen]);

  function openTaskDetail(task: ConciergeTask) {
    setDetailExpenseRequested(false);
    setDetailTaskId(task.id);
    setSearchParams((current) => {
      const next = new URLSearchParams(current);
      next.set("task", task.id);
      return next;
    }, { replace: true });
  }

  function canUseTaskExpenses(task: ConciergeTask) {
    return Boolean(
      user
      && (user.role === "ceo"
        || user.role === "billing"
        || task.assigned_to === user.id
        || task.assigned_by === user.id),
    );
  }

  function createChildTask(parent: ConciergeTask, kind: "task" | "event") {
    openCreateTask();
    setParentTask(parent);
    setInitialKind(kind);
  }

  function openTaskExpense(task: ConciergeTask) {
    if (!canUseTaskExpenses(task)) return;
    setDetailExpenseRequested(true);
    setDetailTaskId(task.id);
    setSearchParams((current) => {
      const next = new URLSearchParams(current);
      next.set("task", task.id);
      return next;
    }, { replace: true });
  }

  async function saveTask(input: SaveConciergeOperationalItemInput): Promise<ConciergeTask> {
    if (submittingTask) throw new Error(labels.updateFailed);
    if (editingTask && !canModifyConciergeTask(editingTask, user?.id, user?.role)) throw new Error(labels.updateFailed);
    setSubmittingTask(true);
    setTaskError("");
    setError("");
    try {
      const { status, ...fields } = input;
      const createRequestId = createTaskRequestIdRef.current ?? crypto.randomUUID();
      if (!editingTask) createTaskRequestIdRef.current = createRequestId;
      const saved = editingTask
        ? await apiFetch<ConciergeTask>(`/concierge-operational-items/${editingTask.id}/update`, {
            method: "POST",
            body: JSON.stringify({
              ...fields,
              status,
              expected_updated_at: editingTask.updated_at,
            }),
          })
        : await apiFetch<ConciergeTask>("/concierge-operational-items", {
            method: "POST",
            body: JSON.stringify({
              ...fields,
              request_id: createRequestId,
              ...(parentTask ? { parent_task_id: parentTask.id } : {}),
            }),
          });
      clearApiCache("/concierge-operational-items");
      setTasks((current) => {
        const exists = current.some((item) => item.id === saved.id);
        return exists
          ? current.map((item) => item.id === saved.id ? saved : item)
          : [...current, saved];
      });
      return saved;
    } catch (saveError) {
      if (isConciergeTaskStaleError(saveError)) requestRefresh();
      setTaskError(conciergeTaskErrorMessage(saveError, lang, labels.updateFailed));
      throw saveError;
    } finally {
      setSubmittingTask(false);
    }
  }

  async function deleteTask(task: ConciergeTask) {
    if (deletingTaskId || !canDeleteConciergeTask(task, user?.id, user?.role)) return;
    setDeletingTaskId(task.id);
    setError("");
    try {
      await apiFetch<void>(`/concierge-operational-items/${task.id}`, { method: "DELETE" });
      clearApiCache("/concierge-operational-items");
      setTasks((current) => current.filter((item) => item.id !== task.id));
      requestRefresh();
      setPendingDeleteTask(null);
      if (detailTaskId === task.id) {
        setDetailTaskId(null);
        const next = new URLSearchParams(searchParams);
        next.delete("task");
        setSearchParams(next, { replace: true });
      }
    } catch (deleteError) {
      setPendingDeleteTask(null);
      setError(conciergeTaskErrorMessage(deleteError, lang, labels.deleteFailed));
    } finally {
      setDeletingTaskId(null);
    }
  }

  async function changeArchiveState(task: ConciergeTask, archive: boolean) {
    if (archivingTaskId || !canModifyConciergeTask(task, user?.id, user?.role)) return;
    const openChildren = archive ? openSubtaskCount(task, tasks) : 0;
    if (openChildren > 0) {
      setParentCloseRequest({
        task,
        openCount: openChildren,
        archive: true,
        run: async (closeChildren) => {
          const status = task.status === "cancelled" ? "cancelled" : "completed";
          if (closeChildren && !(await closeChildrenOf(task, status))) return;
          await applyArchiveState(task, true);
          if (closeChildren) requestRefresh();
        },
      });
      return;
    }
    await applyArchiveState(task, archive);
  }

  async function applyArchiveState(task: ConciergeTask, archive: boolean) {
    setArchivingTaskId(task.id);
    setError("");
    try {
      const updated = await apiFetch<ConciergeTask>(
        `/concierge-operational-items/${task.id}/${archive ? "archive" : "restore"}`,
        { method: "POST" },
      );
      clearApiCache("/concierge-operational-items");
      setTasks((current) => current.map((item) => item.id === updated.id ? updated : item));
    } catch (archiveError) {
      setError(
        conciergeTaskErrorMessage(
          archiveError,
          lang,
          archive ? labels.archiveFailed : labels.restoreFailed,
        ),
      );
    } finally {
      setArchivingTaskId(null);
    }
  }

  if (loading) {
    return (
      <div className="flex min-h-[60vh] items-center justify-center text-sm text-muted-foreground">
        <LoaderCircle className="mr-2 size-4 animate-spin" />
        {labels.loading}
      </div>
    );
  }

  return (
    <div className="space-y-3" data-testid="concierge-task-manager-page">
      <PageHeader
        title={labels.title}
        description={labels.subtitle}
        actions={(
          <>
            {canReadWorkReport ? (
              <Button type="button" variant="outline" className="h-9 rounded-lg px-3.5" data-testid="concierge-work-report-open" onClick={() => setWorkReportOpen(true)}>
                <Gauge />{lang === "de" ? "Zeit und Kilometer" : "Время и километраж"}
              </Button>
            ) : null}
            {isConcierge ? (
              <>
                <Button type="button" variant="outline" className="h-9 rounded-lg px-3.5" data-testid="concierge-my-expenses-open" onClick={() => setMyExpensesOpen(true)}>
                  <Wallet />{lang === "de" ? "Meine Auslagen" : "Мои расходы"}
                </Button>
                <Button type="button" className="h-9 rounded-lg px-3.5" data-testid="concierge-quick-expense-open" onClick={() => setQuickExpenseOpen(true)}>
                  <Plus />{lang === "de" ? "Schnelle Auslage" : "Быстрый расход"}
                </Button>
              </>
            ) : null}
            <Button type="button" className="h-9 rounded-lg px-3.5" onClick={() => openCreateTask()}>
              <Plus />{labels.newTask}
            </Button>
          </>
        )}
      />

      {error ? (
        <div role="alert" className="flex flex-col gap-2 rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2 text-sm text-destructive sm:flex-row sm:items-center sm:justify-between">
          <span>{error}</span>
          {error !== ruleRefusal ? (
            <Button type="button" size="sm" variant="outline" className="shrink-0" onClick={requestRefresh}>
              <RefreshCw />{labels.retry}
            </Button>
          ) : null}
        </div>
      ) : null}

      {orderParam ? (
        <div
          data-testid="concierge-task-order-filter-banner"
          className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-sky-200 bg-sky-50/70 px-3 py-2 text-xs text-sky-900 dark:border-sky-900 dark:bg-sky-950/30 dark:text-sky-100"
        >
          <span>
            {lang === "de"
              ? `Gefiltert nach Auftrag ${tasks.find((item) => item.order_number)?.order_number ?? orderParam}`
              : `Фильтр по заказу ${tasks.find((item) => item.order_number)?.order_number ?? orderParam}`}
          </span>
          <div className="flex flex-wrap items-center gap-2">
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="min-h-10 bg-background text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
              onClick={() => staffGo(`/orders/${encodeURIComponent(orderParam)}`)}
            >
              {lang === "de" ? "Auftrag öffnen" : "Открыть заказ"}
            </Button>
            <Button
              type="button"
              size="sm"
              variant="ghost"
              className="min-h-10 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
              onClick={() => {
                const next = new URLSearchParams(searchParams);
                next.delete("order");
                setSearchParams(next, { replace: true });
              }}
            >
              {lang === "de" ? "Filter entfernen" : "Показать все задачи"}
            </Button>
          </div>
        </div>
      ) : null}

      {leadParam ? (
        <div
          data-testid="concierge-task-lead-filter-banner"
          className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-sky-200 bg-sky-50/70 px-3 py-2 text-xs text-sky-900 dark:border-sky-900 dark:bg-sky-950/30 dark:text-sky-100"
        >
          <span>
            {lang === "de"
              ? `Gefiltert nach Lead ${tasks.find((item) => item.lead_name)?.lead_name ?? leadParam}`
              : `Фильтр по лиду ${tasks.find((item) => item.lead_name)?.lead_name ?? leadParam}`}
          </span>
          <div className="flex flex-wrap items-center gap-2">
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="min-h-10 bg-background text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
              onClick={() => staffGo(`/leads?lead=${encodeURIComponent(leadParam)}`)}
            >
              {lang === "de" ? "Lead öffnen" : "Открыть лид"}
            </Button>
            <Button
              type="button"
              size="sm"
              variant="ghost"
              className="min-h-10 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
              onClick={() => {
                const next = new URLSearchParams(searchParams);
                next.delete("lead");
                setSearchParams(next, { replace: true });
              }}
            >
              {lang === "de" ? "Filter entfernen" : "Показать все задачи"}
            </Button>
          </div>
        </div>
      ) : null}

      <OwnInterpreterBookingsPanel
        onOpenAppointment={(id) => staffGo(`/appointments?appointment=${encodeURIComponent(id)}`)}
      />

      <ConciergeTaskManager
        tasks={tasks}
        refreshing={refreshing}
        assignees={assignees}
        lang={lang}
        now={now}
        initialTiming={timingParam}
        canManageTeam={!isPersonalConcierge && assignees.some((assignee) => assignee.id !== user?.id)}
        currentUserId={user?.id}
        updatingTaskId={updatingTaskId}
        deletingTaskId={deletingTaskId}
        archivingTaskId={archivingTaskId}
        canModifyTask={(task) => canModifyConciergeTask(task, user?.id, user?.role)}
        canDeleteTask={(task) => canDeleteConciergeTask(task, user?.id, user?.role)}
        canChangeTaskStatus={(task) => canChangeConciergeTaskStatus(task, user?.id, user?.role)}
        canAddExpenseToTask={canUseTaskExpenses}
        availableStatusesForTask={(task) => availableConciergeTaskStatuses(task, user?.id, user?.role)}
        onEdit={openEditTask}
        onDelete={setPendingDeleteTask}
        onArchive={(task) => void changeArchiveState(task, true)}
        onRestore={(task) => void changeArchiveState(task, false)}
        onOpen={openTaskDetail}
        onExpense={openTaskExpense}
        onStatusChange={(task, status) => changeTaskStatus(task, status)}
        onCreateAt={(date) => openCreateTask(date)}
      />

      <ConciergeTaskEventDialog
        item={editingTask}
        parentTask={parentTask}
        initialKind={initialKind}
        initialAssigneeId={
          user?.role === "concierge" || user?.role === "interpreter"
            ? user.id
            : parentTask?.assigned_to ?? null
        }
        services={services}
        assignees={assignees}
        currentUserId={user?.id ?? null}
        canAssign={assignees.length > 0}
        canModifyAttachments={Boolean(editingTask && canModifyConciergeTask(editingTask, user?.id, user?.role))}
        showServiceLink={Boolean(editingTask?.concierge_service_id)}
        patients={patients}
        providers={providers}
        projects={
          user?.role === "concierge"
            ? projects.filter(
                (project) =>
                  project.created_by === user.id || project.id === editingTask?.project_id,
              )
            : projects
        }
        initialPatientId={parentTask?.patient_id ?? searchParams.get("patient")}
        initialProviderId={parentTask?.provider_id ?? searchParams.get("provider")}
        initialProjectId={parentTask?.project_id ?? searchParams.get("project")}
        initialDate={initialTaskDate}
        lang={lang}
        open={taskDialogOpen}
        submitting={submittingTask}
        error={taskError}
        onOpenChange={(open) => {
          setTaskDialogOpen(open);
          if (!open) {
            requestRefresh();
            setTaskError("");
            setEditingTask(null);
            setInitialTaskDate(null);
            createTaskRequestIdRef.current = null;
            setSearchParams((current) => {
              const next = new URLSearchParams(current);
              next.delete("create");
              next.delete("patient");
              next.delete("provider");
              next.delete("project");
              return next;
            }, { replace: true });
          }
        }}
        onSave={saveTask}
        onAddReceipt={isConcierge ? openTaskExpense : undefined}
      />

      {reportRequest ? (
        <TaskWorkLogDialog
          task={reportRequest.task}
          lang={lang}
          open
          finishing
          onOpenChange={(open) => { if (!open) setReportRequest(null); }}
          onSaved={(task) => void applyTaskStatus(task, reportRequest.status)}
        />
      ) : null}

      {isConcierge && user ? (
        <>
          <QuickExpenseDialog
            open={quickExpenseOpen}
            onOpenChange={setQuickExpenseOpen}
            currentUserId={user.id}
            lang={lang}
            onSaved={requestRefresh}
            onDiscarded={requestRefresh}
          />
          <Dialog open={myExpensesOpen} onOpenChange={setMyExpensesOpen}>
            <DialogContent className={conciergeDialogContentClassName}>
              <ConciergeDialogHeader icon={Wallet} title={lang === "de" ? "Meine Auslagen" : "Мои расходы"} />
              <ConciergeDialogBody>
                {myExpensesOpen ? (
                  <MyExpensesPanel
                    onOpenTask={(taskId) => {
                      setMyExpensesOpen(false);
                      setDetailTaskId(taskId);
                    }}
                  />
                ) : null}
              </ConciergeDialogBody>
            </DialogContent>
          </Dialog>
        </>
      ) : null}

      {canReadWorkReport && user ? (
        <ConciergeWorkReportDialog
          open={workReportOpen}
          onOpenChange={setWorkReportOpen}
          viewer={{ id: user.id, role: user.role }}
          lang={lang}
          onOpenTask={(taskId) => {
            setWorkReportOpen(false);
            setDetailTaskId(taskId);
          }}
        />
      ) : null}

      <ConciergeTaskDetailDialog
        taskId={detailTaskId}
        relatedTasks={tasks}
        onCreateChild={createChildTask}
        onOpenRelated={openTaskDetail}
        lang={lang}
        open={Boolean(detailTaskId) && !taskDialogOpen}
        openExpenseOnLoad={detailExpenseRequested}
        onOpenChange={(open) => {
          if (open) return;
          setDetailTaskId(null);
          setDetailExpenseRequested(false);
          const next = new URLSearchParams(searchParams);
          next.delete("task");
          setSearchParams(next, { replace: true });
        }}
        onChanged={requestRefresh}
      />

      <ParentCloseChoiceDialog
        request={parentCloseRequest}
        lang={lang}
        onDone={() => setParentCloseRequest(null)}
      />
      <OpenChecklistCompletionDialog
        request={openChecklistRequest}
        lang={lang}
        onDone={() => setOpenChecklistRequest(null)}
      />
      <ParentCompletionSuggestionDialog
        suggestion={completionSuggestion}
        lang={lang}
        onOpenParent={openTaskDetail}
        onComplete={(parent) => void completeParent(parent)}
        onDone={() => setCompletionSuggestion(null)}
      />

      <DirtyDismissConfirmDialog
        open={Boolean(pendingDeleteTask)}
        title={labels.deleteTitle}
        message={labels.deleteMessage}
        cancelLabel={labels.cancel}
        confirmLabel={labels.delete}
        destructive
        confirmDisabled={Boolean(deletingTaskId)}
        onCancel={() => {
          if (!deletingTaskId) setPendingDeleteTask(null);
        }}
        onConfirm={() => {
          if (pendingDeleteTask) void deleteTask(pendingDeleteTask);
        }}
      />
    </div>
  );
}
