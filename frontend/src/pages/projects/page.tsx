import { SectionHeading } from "@/components/ui/section-heading";
import { localizeTaskTitle } from "@/lib/task-labels";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { ArrowLeft, ListTodo, FolderPlus, FolderPen, CalendarDays, CheckCircle2, FolderKanban, LayoutGrid, LoaderCircle, Pencil, Plus, Search, Trash2, UsersRound, Workflow } from "lucide-react";
import { useSearchParams } from "react-router-dom";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { PageHeader } from "@/components/ui-shell";
import { apiFetch, clearApiCache } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { useLang, type Lang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { cn } from "@/lib/utils";
import { TASK_REALTIME_EVENTS, useTaskRealtimeRefresh } from "@/pages/concierge/use-task-realtime";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import type { PatientSummary } from "@/pages/patients/model/list-model";
import { assignableConciergeTaskUsers, conciergeTaskErrorMessage, staffDisplayName, type ConciergeAssignee, type ConciergeTask } from "@/pages/concierge/model";
import {
  ConciergeTaskEventDialog,
  type ConciergeTaskPatientOption,
  type SaveConciergeOperationalItemInput,
} from "@/pages/concierge/task-event-dialog";

import type { Project, ProjectFormValue, ProjectPriority, ProjectStatus, ProjectWorkflowDependency } from "./model";
import { canAddProjectTask, canCreateProject, canManageProject, filterProjectMemberOptions, PROJECT_MEMBER_SEARCH_FROM } from "./model";
import { ProjectWorkflowView } from "./workflow-view";

const copy = {
  ru: {
    title: "Проекты",
    create: "Новый проект",
    overviewView: "Проекты",
    workflowView: "Схема задач",
    empty: "Проектов пока нет",
    emptyHint: "Создайте проект, чтобы объединить команду, сроки и задачи в одном месте.",
    noMatches: "Проекты не найдены",
    noMatchesHint: "Измените поиск или фильтр статуса.",
    clearFilters: "Сбросить фильтры",
    selectHint: "Выберите проект, чтобы увидеть команду, сроки и связанные задачи.",
    search: "Найти проект",
    all: "Все",
    planned: "Запланирован",
    active: "В работе",
    on_hold: "Приостановлен",
    completed: "Завершён",
    cancelled: "Отменён",
    edit: "Изменить проект",
    createTitle: "Создать проект",
    name: "Название",
    namePlaceholder: "Например, запуск нового направления",
    description: "Описание и результат",
    descriptionPlaceholder: "Цель проекта, ожидаемый результат и важные договорённости",
    owner: "Владелец проекта",
    patient: "Пациент / клиент",
    noPatient: "Без привязки к пациенту",
    members: "Команда проекта",
    status: "Статус",
    priority: "Приоритет",
    starts: "Начало",
    due: "Срок",
    low: "Низкий",
    normal: "Обычный",
    high: "Высокий",
    urgent: "Срочный",
    save: "Сохранить",
    cancel: "Отмена",
    loading: "Загрузка проектов",
    loadFailed: "Не удалось загрузить проекты.",
    saveFailed: "Не удалось сохранить проект.",
    taskSaveFailed: "Не удалось создать задачу.",
    apiUnavailable: "Раздел проектов ещё не доступен на этом сервере.",
    tasks: "Задачи проекта",
    newTask: "Создать задачу",
    noTasks: "В проекте пока нет задач.",
    progress: "Выполнено",
    team: "Команда",
    deadline: "Срок",
    noDeadline: "Без срока",
    period: "Период",
    createdBy: "Создал",
    open: "Открыто",
    rangeError: "Срок не может быть раньше начала проекта.",
    memberSearch: "Найти сотрудника",
    noMemberMatches: "Сотрудники не найдены",
    backToList: "К списку проектов",
    in_progress: "В работе",
    review: "На проверке",
  },
  de: {
    title: "Projekte",
    create: "Neues Projekt",
    overviewView: "Projekte",
    workflowView: "Workflow",
    empty: "Noch keine Projekte",
    emptyHint: "Erstellen Sie ein Projekt, um Team, Termine und Aufgaben zusammenzuführen.",
    noMatches: "Keine Projekte gefunden",
    noMatchesHint: "Passen Sie die Suche oder den Statusfilter an.",
    clearFilters: "Filter zurücksetzen",
    selectHint: "Wählen Sie ein Projekt aus, um Team, Termine und Aufgaben zu sehen.",
    search: "Projekt suchen",
    all: "Alle",
    planned: "Geplant",
    active: "In Arbeit",
    on_hold: "Pausiert",
    completed: "Abgeschlossen",
    cancelled: "Storniert",
    edit: "Projekt bearbeiten",
    createTitle: "Projekt erstellen",
    name: "Name",
    namePlaceholder: "z. B. Start eines neuen Bereichs",
    description: "Beschreibung und Ergebnis",
    descriptionPlaceholder: "Ziel, erwartetes Ergebnis und wichtige Vereinbarungen",
    owner: "Projektleitung",
    patient: "Patient / Kunde",
    noPatient: "Ohne Patientenzuordnung",
    members: "Projektteam",
    status: "Status",
    priority: "Priorität",
    starts: "Beginn",
    due: "Fällig",
    low: "Niedrig",
    normal: "Normal",
    high: "Hoch",
    urgent: "Dringend",
    save: "Speichern",
    cancel: "Abbrechen",
    loading: "Projekte werden geladen",
    loadFailed: "Projekte konnten nicht geladen werden.",
    saveFailed: "Projekt konnte nicht gespeichert werden.",
    taskSaveFailed: "Aufgabe konnte nicht erstellt werden.",
    apiUnavailable: "Der Projektbereich ist auf diesem Server noch nicht verfügbar.",
    tasks: "Projektaufgaben",
    newTask: "Aufgabe erstellen",
    noTasks: "Dieses Projekt hat noch keine Aufgaben.",
    progress: "Erledigt",
    team: "Team",
    deadline: "Fällig",
    noDeadline: "Ohne Termin",
    period: "Zeitraum",
    createdBy: "Erstellt von",
    open: "Offen",
    rangeError: "Das Fälligkeitsdatum darf nicht vor dem Projektbeginn liegen.",
    memberSearch: "Mitarbeitende suchen",
    noMemberMatches: "Keine Mitarbeitenden gefunden",
    backToList: "Zur Projektliste",
    in_progress: "In Arbeit",
    review: "In Prüfung",
  },
} as const satisfies Record<Lang, Record<string, string>>;

const statusOrder: ProjectStatus[] = ["planned", "active", "on_hold", "completed", "cancelled"];

function statusClass(status: ProjectStatus) {
  if (status === "active") return "border-sky-200 bg-sky-50 text-sky-700";
  if (status === "completed") return "border-emerald-200 bg-emerald-50 text-emerald-700";
  if (status === "on_hold") return "border-amber-200 bg-amber-50 text-amber-700";
  if (status === "cancelled") return "border-rose-200 bg-rose-50 text-rose-700";
  return "border-orange-200 bg-orange-50 text-orange-700";
}

function priorityClass(priority: ProjectPriority) {
  if (priority === "urgent") return "border-rose-200 bg-rose-50 text-rose-700";
  if (priority === "high") return "border-orange-200 bg-orange-50 text-orange-700";
  if (priority === "low") return "border-slate-200 bg-slate-50 text-slate-600";
  return "border-sky-200 bg-sky-50 text-sky-700";
}

function taskStatusClass(status: string) {
  if (status === "completed") return "border-emerald-200 bg-emerald-50 text-emerald-700";
  if (status === "review") return "border-violet-200 bg-violet-50 text-violet-700";
  if (status === "in_progress") return "border-sky-200 bg-sky-50 text-sky-700";
  if (status === "cancelled") return "border-rose-200 bg-rose-50 text-rose-700";
  return "border-slate-200 bg-slate-50 text-slate-700";
}

function displayApiError(error: unknown, fallback: string, apiUnavailable: string) {
  if (!(error instanceof Error)) return fallback;
  if (/api route not found/i.test(error.message)) return apiUnavailable;
  return error.message || fallback;
}

function dateLabel(value: string | null) {
  if (!value) return null;
  return formatAppDate(value) || value;
}

export function ProjectsPage() {
  const { lang } = useLang();
  const labels = copy[lang];
  const { user } = useAuth();
  const { staffGo } = useStaffNavigate();
  const [searchParams, setSearchParams] = useSearchParams();
  const [projects, setProjects] = useState<Project[]>([]);
  const [assignees, setAssignees] = useState<ConciergeAssignee[]>([]);
  const [patients, setPatients] = useState<PatientSummary[]>([]);
  const [tasks, setTasks] = useState<ConciergeTask[]>([]);
  const [dependencies, setDependencies] = useState<ProjectWorkflowDependency[]>([]);
  const [loading, setLoading] = useState(true);
  const [detailLoading, setDetailLoading] = useState(false);
  const [error, setError] = useState("");
  const [dependencyError, setDependencyError] = useState("");
  const [query, setQuery] = useState("");
  const [status, setStatus] = useState<ProjectStatus | "all">("all");
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<Project | null>(null);
  const [saving, setSaving] = useState(false);
  const [dialogError, setDialogError] = useState("");
  const [deleteCandidate, setDeleteCandidate] = useState<Project | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [deleteError, setDeleteError] = useState("");
  const [taskDialogOpen, setTaskDialogOpen] = useState(false);
  const [taskSubmitting, setTaskSubmitting] = useState(false);
  const [realtimeRequests, setRealtimeRequests] = useState(0);
  const [taskDialogError, setTaskDialogError] = useState("");
  const [taskDraftDefaults, setTaskDraftDefaults] = useState<{
    assignees: ConciergeAssignee[];
    projectId: string;
    patientId: string | null;
  } | null>(null);
  const createTaskRequestIdRef = useRef<string | null>(null);
  const projectListRef = useRef<HTMLElement>(null);
  const projectDetailRef = useRef<HTMLElement>(null);
  const selectedId = searchParams.get("project");
  const activeProjectIdRef = useRef(selectedId);
  const workflowRequestRef = useRef(0);
  const [workflowProjectId, setWorkflowProjectId] = useState<string | null>(null);
  useLayoutEffect(() => {
    activeProjectIdRef.current = selectedId;
    return () => { workflowRequestRef.current += 1; };
  }, [selectedId]);
  const selected = projects.find((project) => project.id === selectedId) ?? null;
  const activeView = searchParams.get("view") === "workflow" ? "workflow" : "overview";
  const taskPatients = useMemo<ConciergeTaskPatientOption[]>(() => patients.map((patient) => ({
    id: patient.id,
    name: [patient.first_name, patient.last_name].filter(Boolean).join(" ") || patient.patient_id,
  })).sort((left, right) => left.name.localeCompare(right.name)), [patients]);
  const taskAssignees = useMemo(
    () => assignableConciergeTaskUsers(assignees, user?.id, user?.role),
    [assignees, user?.id, user?.role],
  );

  useTaskRealtimeRefresh(() => {
    clearApiCache("/projects");
    setRealtimeRequests(current => current + 1);
    void Promise.all([loadProjects(true), selectedId ? loadProjectWorkflow(selectedId) : Promise.resolve()])
      .finally(() => setRealtimeRequests(current => current - 1));
  }, { busy: taskSubmitting, pollingPaused: realtimeRequests > 0, eventTypes: [
    ...TASK_REALTIME_EVENTS,
    "crm_project.created", "crm_project.updated", "crm_project.deleted", "crm_project.workflow_updated",
  ] });

  async function loadProjects(forceFresh = false) {
    setError("");
    try {
      const [projectResult, userRows, patientRows] = await Promise.all([
        apiFetch<Project[]>("/projects", { cacheTtlMs: 10_000, forceFresh })
          .then((value) => ({ value, error: null as unknown }))
          .catch((projectError: unknown) => ({ value: null, error: projectError })),
        apiFetch<ConciergeAssignee[]>("/concierge-operational-items/assignees", { cacheTtlMs: 30_000, forceFresh }).catch(() => user ? [{
          id: user.id,
          name: user.name,
          email: user.email,
          role: user.role,
          is_active: true,
        }] : []),
        // A role without patient access (Sales) gets no patient picker and no
        // 403 in the console (QA E2-04).
        hasCapability(user, "patients.view")
          ? apiFetch<PatientSummary[]>("/patients?active_only=true", { cacheTtlMs: 30_000, forceFresh }).catch(() => [])
          : Promise.resolve<PatientSummary[]>([]),
      ]);
      setAssignees(userRows);
      setPatients(patientRows);
      if (projectResult.error || !projectResult.value) throw projectResult.error;
      // The server scopes the list: a concierge gets the projects it created
      // and those whose team it belongs to (owner decision 2026-11-12).
      setProjects((current) => projectResult.value.map((project) => ({
        ...project,
        members: current.find((entry) => entry.id === project.id)?.members,
      })));
    } catch (loadError) {
      setError(displayApiError(loadError, labels.loadFailed, labels.apiUnavailable));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => { void loadProjects(); }, []);

  const loadProjectWorkflow = useCallback(async (projectId: string, showLoading = false) => {
    if (activeProjectIdRef.current !== projectId) return;
    const requestId = ++workflowRequestRef.current;
    if (showLoading) setDetailLoading(true);
    try {
      const [detail, taskRows, dependencyResult] = await Promise.all([
        apiFetch<Project>(`/projects/${projectId}`, { forceFresh: true }),
        apiFetch<ConciergeTask[]>(`/concierge-operational-items?project_id=${encodeURIComponent(projectId)}&archive=all`, { forceFresh: true }),
        apiFetch<ProjectWorkflowDependency[]>(`/projects/${projectId}/workflow/dependencies`, { forceFresh: true })
          .then((value) => ({ value, error: "" }))
          .catch((dependencyLoadError: unknown) => ({ value: null, error: displayApiError(dependencyLoadError, labels.loadFailed, labels.apiUnavailable) })),
      ]);
      if (projectId !== activeProjectIdRef.current || requestId !== workflowRequestRef.current) return;
      setProjects((current) => current.some((project) => project.id === detail.id)
        ? current.map((project) => project.id === detail.id ? detail : project)
        : [...current, detail]);
      setTasks(taskRows);
      if (dependencyResult.value) setDependencies(dependencyResult.value);
      setDependencyError(dependencyResult.error);
    } catch (workflowError) {
      if (projectId === activeProjectIdRef.current && requestId === workflowRequestRef.current) {
        setDependencyError(displayApiError(workflowError, labels.loadFailed, labels.apiUnavailable));
      }
    } finally {
      if (projectId === activeProjectIdRef.current && requestId === workflowRequestRef.current) setDetailLoading(false);
    }
  }, [labels.apiUnavailable, labels.loadFailed]);

  useEffect(() => {
    setTasks([]);
    setDependencies([]);
    setDependencyError("");
    setWorkflowProjectId(selectedId);
    if (selectedId) void loadProjectWorkflow(selectedId, true);
    else setDetailLoading(false);
  }, [loadProjectWorkflow, selectedId]);

  const filtered = useMemo(() => {
    const needle = query.trim().toLocaleLowerCase();
    return projects.filter((project) => (status === "all" || project.status === status)
      && (!needle || `${project.name} ${project.description ?? ""} ${project.owner_name}`.toLocaleLowerCase().includes(needle)));
  }, [projects, query, status]);

  function selectProject(project: Project, options?: { scrollToDetail?: boolean }) {
    const next = new URLSearchParams(searchParams);
    next.set("project", project.id);
    setSearchParams(next);
    if (
      options?.scrollToDetail &&
      typeof window !== "undefined" &&
      typeof window.matchMedia === "function" &&
      window.matchMedia("(max-width: 1279px)").matches
    ) {
      requestAnimationFrame(() => {
        projectDetailRef.current?.scrollIntoView?.({ behavior: "smooth", block: "start" });
      });
    }
  }

  function selectWorkflowProject(projectId: string) {
    const next = new URLSearchParams(searchParams);
    if (projectId) next.set("project", projectId);
    else next.delete("project");
    next.set("view", "workflow");
    setSearchParams(next);
  }

  function setActiveView(view: "overview" | "workflow") {
    const next = new URLSearchParams(searchParams);
    if (view === "workflow") next.set("view", "workflow");
    else next.delete("view");
    setSearchParams(next, { replace: true });
  }

  function clearSelection() {
    const next = new URLSearchParams(searchParams);
    next.delete("project");
    setSearchParams(next, { replace: true });
  }

  function openCreate() { setDialogError(""); setEditing(null); setDialogOpen(true); }
  function openEdit(project: Project) { setDialogError(""); setEditing(project); setDialogOpen(true); }

  function openCreateTask() {
    if (!selected) return;
    setTaskDialogError("");
    // Background project refreshes must not reinitialize an open task draft.
    setTaskDraftDefaults({ assignees: taskAssignees, projectId: selected.id, patientId: selected.patient_id });
    createTaskRequestIdRef.current = crypto.randomUUID();
    setTaskDialogOpen(true);
  }

  async function saveProject(input: ProjectFormValue) {
    if (saving) return;
    setSaving(true);
    setDialogError("");
    try {
      const saved = await apiFetch<Project>(editing ? `/projects/${editing.id}/update` : "/projects", {
        method: "POST",
        body: JSON.stringify({ ...input, ...(editing ? { expected_updated_at: editing.updated_at } : {}) }),
      });
      clearApiCache("/projects");
      setProjects((current) => current.some((project) => project.id === saved.id)
        ? current.map((project) => project.id === saved.id ? saved : project)
        : [saved, ...current]);
      setDialogOpen(false);
      setEditing(null);
      selectProject(saved);
    } catch (saveError) {
      setDialogError(displayApiError(saveError, labels.saveFailed, labels.apiUnavailable));
    } finally {
      setSaving(false);
    }
  }

  async function saveProjectTask(input: SaveConciergeOperationalItemInput): Promise<ConciergeTask> {
    if (taskSubmitting) throw new Error(labels.taskSaveFailed);
    setTaskSubmitting(true);
    setTaskDialogError("");
    try {
      const { status, ...fields } = input;
      void status;
      const requestId = createTaskRequestIdRef.current ?? crypto.randomUUID();
      createTaskRequestIdRef.current = requestId;
      const saved = await apiFetch<ConciergeTask>("/concierge-operational-items", {
        method: "POST",
        body: JSON.stringify({ ...fields, request_id: requestId }),
      });
      clearApiCache("/concierge-operational-items");
      clearApiCache("/projects");
      if (saved.project_id && saved.project_id === activeProjectIdRef.current) {
        workflowRequestRef.current += 1;
        setTasks((current) => current.some((task) => task.id === saved.id)
          ? current.map((task) => task.id === saved.id ? saved : task)
          : [...current, saved]);
      }
      void loadProjects(true);
      return saved;
    } catch (saveError) {
      setTaskDialogError(conciergeTaskErrorMessage(saveError, lang, labels.taskSaveFailed));
      throw saveError;
    } finally {
      setTaskSubmitting(false);
    }
  }

  async function deleteProject() {
    if (!deleteCandidate || deleting) return;
    setDeleting(true);
    setDeleteError("");
    try {
      await apiFetch<void>(`/projects/${deleteCandidate.id}/delete`, {
        method: "POST",
        body: JSON.stringify({ expected_updated_at: deleteCandidate.updated_at }),
      });
      workflowRequestRef.current += 1;
      clearApiCache("/projects");
      setProjects(current => current.filter(project => project.id !== deleteCandidate.id));
      if (selectedId === deleteCandidate.id) clearSelection();
      setDeleteCandidate(null);
    } catch (failure) {
      setDeleteError(displayApiError(failure, labels.saveFailed, labels.apiUnavailable));
    } finally {
      setDeleting(false);
    }
  }

  async function addWorkflowDependency(taskId: string, dependsOnTaskId: string) {
    if (!selected) return;
    const created = await apiFetch<ProjectWorkflowDependency>(`/projects/${selected.id}/workflow/dependencies`, {
      method: "POST",
      body: JSON.stringify({ task_id: taskId, depends_on_task_id: dependsOnTaskId }),
    });
    if (selected.id !== activeProjectIdRef.current) return;
    workflowRequestRef.current += 1;
    setDependencies((current) => current.some((dependency) => dependency.id === created.id)
      ? current.map((dependency) => dependency.id === created.id ? created : dependency)
      : [...current, created]);
    setDependencyError("");
  }

  async function removeWorkflowDependency(dependencyId: string) {
    if (!selected) return;
    await apiFetch<void>(`/projects/${selected.id}/workflow/dependencies/${dependencyId}/delete`, {
      method: "POST",
    });
    if (selected.id !== activeProjectIdRef.current) return;
    workflowRequestRef.current += 1;
    setDependencies((current) => current.filter((dependency) => dependency.id !== dependencyId));
    setDependencyError("");
  }

  if (loading) return <div className="flex min-h-[60vh] items-center justify-center text-sm text-muted-foreground"><LoaderCircle className="mr-2 size-4 animate-spin" />{labels.loading}</div>;

  const filtersActive = Boolean(query.trim()) || status !== "all";
  const canEditSelected = Boolean(selected && user && canManageProject(selected, user));
  const canAddTask = Boolean(selected && user && canAddProjectTask(selected, user));
  const canCreate = canCreateProject(user?.role);

  return (
    <div className="space-y-3">
      <PageHeader title={labels.title} actions={<>
        {canEditSelected && activeView === "workflow" ? <Button variant="outline" disabled={detailLoading || deleting} onClick={() => { setDeleteError(""); setDeleteCandidate(selected); }}><Trash2 />{lang === "de" ? "Projekt löschen" : "Удалить проект"}</Button> : null}
        {canCreate ? <Button onClick={openCreate}><Plus />{labels.create}</Button> : null}
      </>} />
      {error && activeView === "overview" ? <div role="alert" className="rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2 text-sm text-destructive">{error}</div> : null}
      <div className="flex justify-center">
        <div className="inline-flex max-w-full gap-1 overflow-x-auto rounded-xl border bg-card p-1 shadow-sm" role="tablist" aria-label={labels.title}>
          <Button type="button" size="sm" variant="ghost" data-workspace-tab role="tab" aria-selected={activeView === "overview"} className="shrink-0" onClick={() => setActiveView("overview")}><LayoutGrid />{labels.overviewView}</Button>
          <Button type="button" size="sm" variant="ghost" data-workspace-tab role="tab" aria-selected={activeView === "workflow"} className="shrink-0" onClick={() => setActiveView("workflow")}><Workflow />{labels.workflowView}</Button>
        </div>
      </div>

      {activeView === "workflow" ? (
        <ProjectWorkflowView
          key={selectedId ?? "none"}
          projects={projects}
          selected={selected}
          tasks={workflowProjectId === selectedId ? tasks : []}
          dependencies={workflowProjectId === selectedId ? dependencies : []}
          loading={detailLoading || workflowProjectId !== selectedId}
          projectError={error}
          dependencyError={dependencyError}
          canManage={canEditSelected}
          onSelectProject={selectWorkflowProject}
          onCreateProject={canCreate ? openCreate : undefined}
          onCreateTask={canAddTask ? openCreateTask : undefined}
          onOpenTask={(taskId) => staffGo(`/task-manager?task=${taskId}`)}
          onAddDependency={addWorkflowDependency}
          onRemoveDependency={removeWorkflowDependency}
          onRetry={() => { if (selectedId) void loadProjectWorkflow(selectedId, true); }}
        />
      ) : (
        <>
      <div className="flex flex-col gap-2 rounded-xl border bg-card p-3 sm:flex-row sm:items-center">
        <div className="relative min-w-0 flex-1"><Search className="absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" /><Input value={query} className="pl-9" placeholder={labels.search} onChange={(event) => setQuery(event.target.value)} /></div>
        <div className="flex max-w-full gap-1 overflow-x-auto rounded-lg bg-muted/50 p-1">
          {(["all", ...statusOrder] as const).map((value) => <Button key={value} type="button" size="sm" variant="ghost" data-workspace-tab aria-pressed={status === value} className="h-8 shrink-0 text-xs" onClick={() => setStatus(value)}>{labels[value]}</Button>)}
        </div>
      </div>

      <div className="grid items-start gap-3 xl:grid-cols-[minmax(0,1fr)_minmax(22rem,0.44fr)]">
        <section ref={projectListRef} className="min-w-0 scroll-mt-4">
          {filtered.length ? (
            <div className="grid gap-3 md:grid-cols-2 2xl:grid-cols-3">
              {filtered.map((project) => {
                const progress = project.task_total ? Math.round((project.task_completed / project.task_total) * 100) : 0;
                return (
                  <button key={project.id} type="button" className={`min-w-0 rounded-xl border bg-card p-3 text-left transition hover:border-ring ${selectedId === project.id ? "border-ring ring-1 ring-ring/20" : ""}`} onClick={() => selectProject(project, { scrollToDetail: true })}>
                    <div className="flex items-start justify-between gap-2"><Badge variant="outline" className={statusClass(project.status)}>{labels[project.status]}</Badge><Badge variant="outline" className={priorityClass(project.priority)}>{labels[project.priority]}</Badge></div>
                    <h2 className="mt-2 line-clamp-2 text-base font-semibold text-foreground">{project.name}</h2>
                    <p className="mt-1 line-clamp-2 text-sm text-muted-foreground">{project.description || "—"}</p>
                    <div className="mt-3 h-1.5 overflow-hidden rounded-full bg-muted"><div className="h-full rounded-full bg-[var(--heading-marker)]" style={{ width: `${progress}%` }} /></div>
                    <div className="mt-2 flex items-center justify-between text-xs text-muted-foreground"><span>{labels.progress}: {project.task_completed}/{project.task_total}</span><span>{progress}%</span></div>
                    <div className="mt-2 grid gap-1.5 border-t pt-2 text-sm text-muted-foreground"><span className="flex min-w-0 items-center gap-2"><UsersRound className="size-4 shrink-0" /><span className="truncate text-foreground">{project.owner_name}</span><span>+{Math.max(project.member_count - 1, 0)}</span></span><span className="flex items-center gap-2"><CalendarDays className="size-4" />{dateLabel(project.due_on) ?? labels.noDeadline}</span></div>
                  </button>
                );
              })}
            </div>
          ) : <div className="flex min-h-40 flex-col items-center justify-center rounded-xl border border-dashed bg-card p-4 text-center"><FolderKanban className="size-6 text-foreground" /><h2 className="mt-3 font-semibold">{filtersActive ? labels.noMatches : labels.empty}</h2><p className="mt-1 max-w-md text-sm text-muted-foreground">{filtersActive ? labels.noMatchesHint : labels.emptyHint}</p>{filtersActive ? <Button className="mt-4" variant="outline" onClick={() => { setQuery(""); setStatus("all"); }}>{labels.clearFilters}</Button> : canCreate ? <Button className="mt-4" onClick={openCreate}><Plus />{labels.create}</Button> : null}</div>}
        </section>

        <aside ref={projectDetailRef} className="min-w-0 scroll-mt-4 rounded-xl border bg-card p-3 xl:sticky xl:top-3 xl:max-h-[calc(var(--vvh,100dvh)-7rem)] xl:overflow-y-auto">
          {selected ? <>
            <div className="mb-3 border-b border-border/60 pb-2 xl:hidden">
              <Button
                type="button"
                size="sm"
                variant="ghost"
                data-testid="project-detail-back-to-list"
                className="-ml-2 min-h-10 px-2 text-xs text-muted-foreground hover:text-foreground pointer-coarse:min-h-11"
                onClick={() => projectListRef.current?.scrollIntoView?.({ behavior: "smooth", block: "start" })}
              >
                <ArrowLeft className="size-4" />
                {labels.backToList}
              </Button>
            </div>
            <div className="flex flex-wrap items-start justify-between gap-3">
              <div className="flex flex-wrap gap-1.5"><Badge variant="outline" className={statusClass(selected.status)}>{labels[selected.status]}</Badge><Badge variant="outline" className={priorityClass(selected.priority)}>{labels[selected.priority]}</Badge></div>
              {canEditSelected ? <div className="ml-auto flex shrink-0 gap-1">
                <Button size="icon" variant="outline" disabled={detailLoading || !selected.members} aria-label={labels.edit} onClick={() => openEdit(selected)}><Pencil /></Button>
                <Button variant="outline" disabled={detailLoading || deleting} aria-label={lang === "de" ? "Projekt löschen" : "Удалить проект"} onClick={() => { setDeleteError(""); setDeleteCandidate(selected); }}><Trash2 />{lang === "de" ? "Löschen" : "Удалить"}</Button>
              </div> : null}
            </div>
            <h2 className="mt-2 break-words text-lg font-semibold">{selected.name}</h2>
            <p className="mt-1 whitespace-pre-wrap break-words text-sm text-muted-foreground">{selected.description || "—"}</p>
            <div className="mt-4 grid grid-cols-2 gap-2 text-sm"><div className="min-w-0 rounded-lg bg-muted/40 p-3"><p className="text-xs text-muted-foreground">{labels.owner}</p><p className="mt-1 break-words font-medium" title={selected.owner_name}>{selected.owner_name}</p></div><div className="min-w-0 rounded-lg bg-muted/40 p-3"><p className="text-xs text-muted-foreground">{labels.deadline}</p><p className="mt-1 font-medium">{dateLabel(selected.due_on) ?? labels.noDeadline}</p></div></div>
            <div className="mt-2 rounded-lg bg-muted/40 p-3 text-sm"><div className="flex items-center justify-between text-xs text-muted-foreground"><span>{labels.progress}</span><span>{selected.task_completed}/{selected.task_total}</span></div><div className="mt-2 h-1.5 overflow-hidden rounded-full bg-background" role="progressbar" aria-label={labels.progress} aria-valuemin={0} aria-valuemax={selected.task_total || 1} aria-valuenow={selected.task_completed}><div className="h-full rounded-full bg-[var(--heading-marker)]" style={{ width: `${selected.task_total ? Math.round((selected.task_completed / selected.task_total) * 100) : 0}%` }} /></div></div>
            {selected.starts_on || selected.due_on ? <div className="mt-2 rounded-lg border px-3 py-2 text-sm"><span className="text-muted-foreground">{labels.period}: </span><span className="font-medium">{dateLabel(selected.starts_on) ?? "—"} – {dateLabel(selected.due_on) ?? labels.noDeadline}</span></div> : null}
            {selected.patient_name ? <button type="button" className="mt-2 w-full rounded-lg border px-3 py-2 text-left text-sm transition-colors hover:border-ring hover:bg-muted" onClick={() => staffGo(`/patients/${selected.patient_id}`)}><span className="text-muted-foreground">{labels.patient}: </span><span className="break-words font-medium">{selected.patient_name}</span></button> : null}
            <div className="mt-4"><h3 className="text-sm font-semibold"><SectionHeading icon={UsersRound}>{labels.team}</SectionHeading> <Badge variant="secondary">{selected.member_count}</Badge></h3><div className="mt-2 flex flex-wrap gap-1.5">{selected.members?.length ? selected.members.map((member) => <Badge key={member.id} variant="outline" className={cn("max-w-full", member.id === selected.owner_id ? "border-orange-200 bg-orange-50 text-orange-700" : "bg-background")} title={member.name}><UsersRound className="mr-1 size-3 shrink-0" /><span className="truncate">{member.name}</span></Badge>) : <span className="text-sm text-muted-foreground">—</span>}</div></div>
            <div className="mt-3 flex items-center justify-between"><h3 className="font-semibold"><SectionHeading icon={ListTodo}>{labels.tasks}</SectionHeading> <Badge variant="secondary">{selected.task_total}</Badge></h3>{canAddTask ? <Button size="sm" onClick={openCreateTask}><Plus />{labels.newTask}</Button> : null}</div>
            <div className="mt-3 space-y-2">{detailLoading ? <div className="py-8 text-center"><LoaderCircle className="mx-auto size-5 animate-spin text-muted-foreground" /></div> : tasks.length ? tasks.map((task) => <button key={task.id} type="button" className="flex w-full items-start gap-3 rounded-lg border p-3 text-left hover:border-ring" onClick={() => staffGo(`/task-manager?task=${task.id}`)}><CheckCircle2 className={`mt-0.5 size-4 shrink-0 ${task.status === "completed" ? "text-emerald-600" : "text-muted-foreground"}`} /><span className="min-w-0 flex-1"><span className="block break-words font-medium text-foreground">{localizeTaskTitle(task.title, lang)}</span><span className="mt-1 block break-words text-xs text-muted-foreground">{task.assigned_to_name}{task.due_at ? ` · ${formatAppDate(task.due_at)}` : ""}</span></span><Badge variant="outline" className={`shrink-0 text-[10px] ${taskStatusClass(task.status)}`}>{labels[task.status as keyof typeof labels] ?? task.status}</Badge></button>) : <p className="rounded-lg border border-dashed p-3 text-center text-sm text-muted-foreground">{labels.noTasks}</p>}</div>
            <p className="mt-4 break-words text-xs text-muted-foreground">{labels.createdBy}: {selected.created_by_name}</p>
          </> : <div className="flex min-h-40 flex-col items-center justify-center px-6 text-center text-sm text-muted-foreground"><FolderKanban className="mb-2 size-6 text-foreground" />{labels.selectHint}</div>}
        </aside>
      </div>
        </>
      )}

      <ProjectDialog open={dialogOpen} editing={editing} assignees={assignees} patients={patients} lang={lang} saving={saving} error={dialogError} onOpenChange={(open) => { setDialogOpen(open); if (!open) setDialogError(""); }} onSave={saveProject} currentUserId={user?.id ?? ""} />
      <Dialog open={Boolean(deleteCandidate)} onOpenChange={open => { if (!open && !deleting) setDeleteCandidate(null); }}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader><DialogTitle><SectionHeading icon={Trash2}>{lang === "de" ? "Projekt löschen" : "Удалить проект"}</SectionHeading></DialogTitle></DialogHeader>
          <p className="break-words text-sm font-medium">{deleteCandidate?.name}</p>
          <p className="text-sm text-muted-foreground">{lang === "de" ? "Das Projekt wird aus der Liste entfernt." : "Проект будет удалён из списка."}</p>
          {deleteError ? <p role="alert" className="text-sm text-destructive">{deleteError}</p> : null}
          <DialogFooter>
            <Button variant="outline" disabled={deleting} onClick={() => setDeleteCandidate(null)}>{labels.cancel}</Button>
            <Button variant="destructive" disabled={deleting} onClick={() => void deleteProject()}>{deleting ? <LoaderCircle className="animate-spin" /> : <Trash2 />}{lang === "de" ? "Löschen" : "Удалить"}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <ConciergeTaskEventDialog
        item={null}
        services={[]}
        assignees={taskDraftDefaults?.assignees ?? taskAssignees}
        currentUserId={user?.id ?? null}
        canAssign={taskAssignees.length > 0}
        canModifyAttachments={false}
        showServiceLink={false}
        patients={taskPatients}
        providers={[]}
        projects={projects.filter((project) => !user || canAddProjectTask(project, user))}
        initialPatientId={taskDraftDefaults?.patientId ?? null}
        initialProjectId={taskDraftDefaults?.projectId ?? null}
        lang={lang}
        open={taskDialogOpen}
        submitting={taskSubmitting}
        error={taskDialogError}
        onOpenChange={(open) => {
          setTaskDialogOpen(open);
          if (!open) {
            setTaskDialogError("");
            createTaskRequestIdRef.current = null;
          }
        }}
        onSave={saveProjectTask}
      />
    </div>
  );
}

function ProjectDialog({ open, editing, assignees, patients, lang, saving, error, onOpenChange, onSave, currentUserId }: {
  open: boolean; editing: Project | null; assignees: ConciergeAssignee[]; patients: PatientSummary[]; lang: Lang; saving: boolean; error: string;
  onOpenChange: (open: boolean) => void; onSave: (input: ProjectFormValue) => Promise<void>; currentUserId: string;
}) {
  const labels = copy[lang];
  const [name, setName] = useState(""); const [description, setDescription] = useState("");
  const [status, setStatus] = useState<ProjectStatus>("planned"); const [priority, setPriority] = useState<ProjectPriority>("normal");
  const [ownerId, setOwnerId] = useState(""); const [patientId, setPatientId] = useState("");
  const [startsOn, setStartsOn] = useState(""); const [dueOn, setDueOn] = useState(""); const [memberIds, setMemberIds] = useState<string[]>([]);
  const [rangeError, setRangeError] = useState(false); const [memberQuery, setMemberQuery] = useState("");
  const visibleMembers = filterProjectMemberOptions(assignees, memberQuery, [...memberIds, ownerId]);
  useEffect(() => { if (!open) return; setName(editing?.name ?? ""); setDescription(editing?.description ?? ""); setStatus(editing?.status ?? "planned"); setPriority(editing?.priority ?? "normal"); setOwnerId(editing?.owner_id ?? currentUserId); setPatientId(editing?.patient_id ?? ""); setStartsOn(editing?.starts_on ?? ""); setDueOn(editing?.due_on ?? ""); setMemberIds(editing?.members?.map((member) => member.id) ?? [editing?.owner_id ?? currentUserId].filter(Boolean)); setRangeError(false); setMemberQuery(""); }, [currentUserId, editing, open]);
  async function submit(event: FormEvent) { event.preventDefault(); if (startsOn && dueOn && dueOn < startsOn) { setRangeError(true); return; } setRangeError(false); await onSave({ name: name.trim(), description: description.trim() || null, status, priority, owner_id: ownerId, patient_id: patientId || null, starts_on: startsOn || null, due_on: dueOn || null, member_ids: Array.from(new Set([...memberIds, ownerId])) }); }
  return <Dialog requireChanges={Boolean(editing)} open={open} onOpenChange={onOpenChange}><DialogContent className="flex max-h-[calc(var(--vvh,100dvh)-2rem)] flex-col gap-0 overflow-hidden p-0 sm:w-[calc(100vw-2rem)] sm:max-w-3xl"><DialogHeader className="shrink-0 border-b border-border/70 px-4 py-3 pr-12 sm:px-5 sm:pr-14"><DialogTitle><SectionHeading icon={editing ? FolderPen : FolderPlus}>{editing ? labels.edit : labels.createTitle}</SectionHeading></DialogTitle></DialogHeader><form onSubmit={(event) => void submit(event)} className="flex min-h-0 flex-1 flex-col">
    <div className="min-h-0 flex-1 space-y-3 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] p-4 sm:p-5">
    {error ? <div role="alert" className="rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2 text-sm text-destructive">{error}</div> : null}
    <label className="grid gap-1 font-mono text-xs font-medium [&>input]:font-sans [&>textarea]:font-sans [&>select]:font-sans [&>button]:font-sans">{labels.name}<Input required maxLength={255} value={name} placeholder={labels.namePlaceholder} onChange={(event) => setName(event.target.value)} /></label>
    <label className="grid gap-1 font-mono text-xs font-medium [&>input]:font-sans [&>textarea]:font-sans [&>select]:font-sans [&>button]:font-sans">{labels.description}<textarea className="min-h-24 rounded-md border bg-field px-3 py-2 text-base lg:text-sm pointer-coarse:text-base text-foreground outline-none placeholder:text-[var(--control-placeholder,var(--muted-foreground))] focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/30" maxLength={8000} value={description} placeholder={labels.descriptionPlaceholder} onChange={(event) => setDescription(event.target.value)} /></label>
    <div className="grid gap-3 sm:grid-cols-2"><label className="grid gap-1 font-mono text-xs font-medium [&>input]:font-sans [&>textarea]:font-sans [&>select]:font-sans [&>button]:font-sans">{labels.owner}<NativeComboboxSelect value={ownerId} required onChange={(event) => setOwnerId(event.target.value)}>{assignees.map((assignee) => <option key={assignee.id} value={assignee.id}>{staffDisplayName(assignee)}</option>)}</NativeComboboxSelect></label><label className="grid gap-1 font-mono text-xs font-medium [&>input]:font-sans [&>textarea]:font-sans [&>select]:font-sans [&>button]:font-sans">{labels.patient}<NativeComboboxSelect value={patientId} onChange={(event) => setPatientId(event.target.value)}><option value="">{labels.noPatient}</option>{patients.map((patient) => <option key={patient.id} value={patient.id}>{[patient.first_name, patient.last_name].filter(Boolean).join(" ") || patient.patient_id}</option>)}</NativeComboboxSelect></label></div>
    <div className="grid gap-3 sm:grid-cols-2"><label className="grid gap-1 font-mono text-xs font-medium [&>input]:font-sans [&>textarea]:font-sans [&>select]:font-sans [&>button]:font-sans">{labels.status}<NativeComboboxSelect className="h-9 rounded-md border bg-field px-3 text-base lg:text-sm pointer-coarse:text-base" value={status} onChange={(event) => setStatus(event.target.value as ProjectStatus)}>{statusOrder.map((value) => <option key={value} value={value}>{labels[value]}</option>)}</NativeComboboxSelect></label><label className="grid gap-1 font-mono text-xs font-medium [&>input]:font-sans [&>textarea]:font-sans [&>select]:font-sans [&>button]:font-sans">{labels.priority}<NativeComboboxSelect className="h-9 rounded-md border bg-field px-3 text-base lg:text-sm pointer-coarse:text-base" value={priority} onChange={(event) => setPriority(event.target.value as ProjectPriority)}>{(["low", "normal", "high", "urgent"] as const).map((value) => <option key={value} value={value}>{labels[value]}</option>)}</NativeComboboxSelect></label></div>
    <div className="grid gap-3 sm:grid-cols-2"><label className="grid gap-1 font-mono text-xs font-medium [&>input]:font-sans [&>textarea]:font-sans [&>select]:font-sans [&>button]:font-sans">{labels.starts}<Input type="date" value={startsOn} onChange={(event) => { setStartsOn(event.target.value); setRangeError(false); }} /></label><label className="grid gap-1 font-mono text-xs font-medium [&>input]:font-sans [&>textarea]:font-sans [&>select]:font-sans [&>button]:font-sans">{labels.due}<Input type="date" value={dueOn} aria-invalid={rangeError || undefined} aria-describedby={rangeError ? "project-range-error" : undefined} onChange={(event) => { setDueOn(event.target.value); setRangeError(false); }} /></label></div>
    {rangeError ? <p id="project-range-error" role="alert" className="text-sm text-destructive">{labels.rangeError}</p> : null}
    <fieldset className="min-w-0 rounded-lg border p-3"><legend className="px-1 text-sm font-medium">{labels.members}</legend>{assignees.length > PROJECT_MEMBER_SEARCH_FROM ? <div className="relative mb-2"><Search className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" /><Input type="search" className="pl-8" value={memberQuery} placeholder={labels.memberSearch} aria-label={labels.memberSearch} onChange={(event) => setMemberQuery(event.target.value)} /></div> : null}<div className="grid max-h-40 grid-cols-1 gap-2 overflow-y-auto sm:grid-cols-2">{visibleMembers.length === 0 ? <p className="px-2 py-1.5 text-sm text-muted-foreground">{labels.noMemberMatches}</p> : null}{visibleMembers.map((assignee) => <label key={assignee.id} className="flex min-w-0 items-center gap-2 rounded-md px-2 py-1.5 text-sm hover:bg-muted/50" title={staffDisplayName(assignee)}><input type="checkbox" className="size-4 accent-primary" checked={memberIds.includes(assignee.id) || ownerId === assignee.id} disabled={ownerId === assignee.id} onChange={(event) => setMemberIds((current) => event.target.checked ? [...current, assignee.id] : current.filter((id) => id !== assignee.id))} /><span className="truncate">{staffDisplayName(assignee)}</span></label>)}</div></fieldset>
    </div>
    <DialogFooter className="mx-0 mb-0 shrink-0 border-t border-border/70 bg-card px-4 pt-3 pb-[max(0.75rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))] sm:px-5"><Button type="button" variant="outline" onClick={() => onOpenChange(false)}>{labels.cancel}</Button><Button type="submit" disabled={saving || !name.trim() || !ownerId}>{saving ? <LoaderCircle className="animate-spin" /> : null}{labels.save}</Button></DialogFooter>
  </form></DialogContent></Dialog>;
}
