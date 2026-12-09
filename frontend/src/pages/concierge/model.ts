import { appDateKey } from "@/lib/app-time-zone";
import { hasCapability } from "@/lib/permissions";
import { localizeTaskNote, localizeTaskTitle } from "@/lib/task-labels";

export const CONCIERGE_SERVICE_STATUSES = [
  "planned",
  "booked",
  "confirmed",
  "in_service",
  "completed",
  "cancelled",
] as const;

export type ConciergeServiceStatus = (typeof CONCIERGE_SERVICE_STATUSES)[number];

export const CONCIERGE_KEY_ACTIONS = [
  "received",
  "stored",
  "handed_over",
  "returned",
] as const;

export type ConciergeKeyAction = (typeof CONCIERGE_KEY_ACTIONS)[number];

export type ConciergeService = {
  id: string;
  /** The title is a placeholder hiding a medical appointment or provider. */
  title_redacted?: boolean;
  patient_id: string;
  patient_name: string;
  patient_pid: string;
  appointment_id: string | null;
  appointment_title: string | null;
  task_eligible?: boolean;
  linked_task_id?: string | null;
  /** Status of the service's task, the single source of truth of the service. */
  linked_task_status?: string | null;
  /** Service statuses the current user may pick now (task rules). */
  allowed_statuses?: string[];
  /** Billing statuses the current user may pick now. */
  allowed_billing_statuses?: string[];
  /** Amounts are locked once the service is billed. */
  financial_locked?: boolean;
  /** Set while a partner booking waits for a decision after its appointment was cancelled. */
  booking_decision_required_at?: string | null;
  provider_id: string | null;
  provider_name: string | null;
  assigned_concierge_id: string | null;
  assigned_concierge_name: string | null;
  taxonomy_node_code: string | null;
  taxonomy_node_name_de: string | null;
  taxonomy_node_name_ru: string | null;
  title: string;
  status: ConciergeServiceStatus;
  booking_reference: string | null;
  vendor_name: string | null;
  vendor_contact: string | null;
  service_address: string | null;
  starts_at: string | null;
  ends_at: string | null;
  cost_estimate: string | null;
  actual_cost: string | null;
  currency: string;
  billing_status: string;
  service_notes?: string | null;
  key_status: ConciergeKeyAction | null;
  key_responsible_user_id: string | null;
  key_responsible_user_name: string | null;
  key_status_at: string | null;
  request_source: string;
  created_at: string;
  updated_at: string;
};

export type ConciergeKeyEvent = {
  id: string;
  concierge_service_id: string;
  action: ConciergeKeyAction;
  responsible_user_id: string;
  responsible_user_name: string;
  occurred_at: string;
  note: string | null;
  recorded_by: string;
  recorded_by_name: string;
  created_at: string;
};

export type RecordConciergeKeyEventResponse = {
  event: ConciergeKeyEvent;
  key_status: ConciergeKeyAction;
  key_responsible_user_id: string;
  key_responsible_user_name: string;
  key_status_at: string;
};

export const CONCIERGE_PARTNER_CHANNELS = [
  "phone",
  "email",
  "messaging",
  "in_person",
  "other",
] as const;

export type ConciergePartnerChannel = (typeof CONCIERGE_PARTNER_CHANNELS)[number];
export type ConciergePartnerDirection = "outbound" | "inbound";
export type ConciergePartnerOutcome =
  | "no_answer"
  | "reached"
  | "quote_requested"
  | "quote_received"
  | "follow_up_needed"
  | "booking_requested"
  | "booking_confirmed"
  | "declined"
  | "cancelled";

export type ConciergePartnerInteraction = {
  id: string;
  concierge_service_id: string;
  provider_id: string;
  provider_name: string;
  channel: ConciergePartnerChannel;
  direction: ConciergePartnerDirection;
  outcome: ConciergePartnerOutcome;
  occurred_at: string;
  contact_person: string | null;
  note: string | null;
  quoted_cost: string | null;
  quoted_currency: string | null;
  applied_as_cost_estimate_at: string | null;
  applied_by: string | null;
  applied_by_name: string | null;
  recorded_by: string;
  recorded_by_name: string;
  created_at: string;
};

export type ApplyPartnerQuoteResponse = {
  interaction_id: string;
  cost_estimate: string;
  currency: string;
  applied_as_cost_estimate_at: string;
  applied_by: string;
  applied_by_name: string;
};

export type ConciergeTaskStatus = "open" | "in_progress" | "on_hold" | "review" | "completed" | "cancelled";

export type ConciergeTask = {
  id: string;
  parent_task_id?: string | null;
  child_count?: number;
  /** Direct children that are completed / still open (not cancelled). */
  child_completed_count?: number;
  child_open_count?: number;
  kind: "task" | "event";
  title: string;
  note: string | null;
  assigned_to: string;
  assigned_to_name: string;
  /** false when the assignee's account was deactivated (not reassigned automatically). */
  assigned_to_active?: boolean;
  assigned_by: string;
  assigned_by_name: string;
  assigned_by_role?: string | null;
  /**
   * Whether the caller may edit, close, archive or delete the task (its
   * creator, or a higher role whose reach covers the task: a patient manager
   * only for the patients of its pool). Sent by the work center; the role
   * hierarchy below is the fallback for payloads without it.
   */
  can_manage?: boolean;
  concierge_service_id: string | null;
  /**
   * The task's concierge service is billed or settled: it stays completed
   * until a billing reversal or credit note (the server refuses a reopen).
   */
  service_billing_locked?: boolean;
  due_at: string | null;
  starts_at: string | null;
  ends_at: string | null;
  location: string | null;
  priority: string;
  status: ConciergeTaskStatus;
  reminder_at: string | null;
  reminder_sent_at: string | null;
  checklist_total: number;
  checklist_completed: number;
  comment_count: number;
  attachment_count?: number;
  completed_at: string | null;
  archived_at: string | null;
  archived_by: string | null;
  archived_by_name: string | null;
  created_at: string;
  updated_at: string;
  task_audience: "internal" | "external";
  patient_id: string | null;
  patient_name: string | null;
  patient_birth_date: string | null;
  provider_id: string | null;
  provider_name: string | null;
  provider_phone: string | null;
  provider_email: string | null;
  project_id: string | null;
  project_name: string | null;
  /** Order the task belongs to, e.g. a generated order checklist task. */
  order_id?: string | null;
  order_number?: string | null;
  /** Lead the task belongs to before (or across) conversion to a patient. */
  lead_id?: string | null;
  lead_name?: string | null;
  /** Order or patient checklist item this task carries out. */
  workflow_checklist_item_id?: string | null;
  workflow_checklist_scope_type?: "order" | "patient" | null;
  workflow_checklist_scope_id?: string | null;
  /** Its checklist item belongs to a cancelled or completed order: the closed task is not reopened. */
  order_checklist_closed?: boolean;
  external_assignee_type: string | null;
  external_assignee_name: string | null;
  external_assignee_phone: string | null;
  external_assignee_email: string | null;
};

export type ConciergeAssignee = {
  id: string;
  name: string;
  email: string;
  role: string;
  is_active: boolean;
};

/**
 * The name a staff member is shown under; an account without a name falls
 * back to its e-mail so it can still be told apart (QA 2026-11-12 B-11).
 */
export function staffDisplayName(user: { name?: string | null; email?: string | null }) {
  return user.name?.trim() || user.email?.trim() || "—";
}

/** Roles holding `tasks.use` (the registry mirror); the hierarchy below stays role-based. */
export const TASK_MANAGER_ROLES = [
  "ceo",
  "ceo_assistant",
  "billing",
  "patient_manager",
  "sales",
  "concierge",
  "teamlead_interpreter",
  "interpreter",
] as const;

function participatesInTaskManager(role: string | null | undefined) {
  return hasCapability(role, "tasks.use");
}

/** Roles that assign tasks to the concierge. */
const MANAGEMENT_ROLES = new Set(["ceo_assistant", "billing", "patient_manager", "sales"]);
/**
 * Roles that change concierge tasks by rank (within their reach, which only
 * the server knows: see `can_manage`). The CEO assistant reads every task but
 * changes only its own.
 */
const CONCIERGE_SUPERVISOR_ROLES = new Set(["billing", "patient_manager", "sales"]);

function canManageConciergeTaskCreatorRole(
  actorRole: string | null | undefined,
  creatorRole: string | null | undefined,
) {
  if (!actorRole || !creatorRole) return false;
  if (actorRole === "ceo") return creatorRole !== "ceo";
  if (CONCIERGE_SUPERVISOR_ROLES.has(actorRole)) return creatorRole === "concierge";
  if (actorRole === "teamlead_interpreter") return creatorRole === "interpreter";
  return false;
}

/** Task manager assignees include every active role participating in the task hierarchy. */
export function filterConciergeTaskAssignees(users: ConciergeAssignee[]) {
  return users
    .filter((user) => user.is_active && participatesInTaskManager(user.role))
    // A nameless account is listed under its e-mail, never as a blank row (QA 2026-11-12 B-11).
    .map((user) => (user.name?.trim() ? user : { ...user, name: staffDisplayName(user) }))
    .sort((left, right) => left.name.localeCompare(right.name));
}

export function canAssignConciergeTaskToRole(actorRole: string | null | undefined, targetRole: string) {
  if (!actorRole || !participatesInTaskManager(actorRole) || !participatesInTaskManager(targetRole)) {
    return false;
  }
  if (actorRole === targetRole) return true;
  if (actorRole === "ceo") return true;
  if (MANAGEMENT_ROLES.has(actorRole)) return targetRole === "concierge";
  if (actorRole === "teamlead_interpreter") return targetRole === "interpreter";
  return false;
}

export function assignableConciergeTaskUsers(
  users: ConciergeAssignee[],
  actorId: string | null | undefined,
  actorRole: string | null | undefined,
) {
  return filterConciergeTaskAssignees(users).filter(
    (candidate) => candidate.id === actorId || canAssignConciergeTaskToRole(actorRole, candidate.role),
  );
}

/**
 * Server-side visibility is authoritative: executors see assigned/created
 * tasks, managers also see the tasks of roles they supervise, and CEO sees all.
 */
export function conciergeOperationalItemsListPath(
  actorId: string | null | undefined,
  actorRole: string | null | undefined,
  archive: "active" | "archived" | "all" = "all",
) {
  const params = new URLSearchParams({ archive });
  void actorId;
  void actorRole;
  return `/concierge-operational-items?${params.toString()}`;
}

/**
 * Keep personal task workspaces defensive even when an older backend returns
 * a broader management queue. Managers still rely on the server-side scope,
 * while executors see tasks they own or created and the tasks of projects the
 * server shares with them (it lists a project task to an executor only through
 * project membership — the rule the project page uses; QA 2026-11-12
 * system-D F5).
 */
export function conciergeTasksVisibleToActor(
  tasks: ConciergeTask[],
  actorId: string | null | undefined,
  actorRole: string | null | undefined,
): ConciergeTask[] {
  if (!actorId) return [];
  if (actorRole !== "concierge" && actorRole !== "interpreter") return tasks;
  return tasks.filter(
    (task) =>
      task.assigned_to === actorId ||
      task.assigned_by === actorId ||
      Boolean(task.project_id),
  );
}

/** Tasks shown in the compact personal queue are strictly assigned to the actor. */
export function conciergeTasksAssignedToActor(
  tasks: ConciergeTask[],
  actorId: string | null | undefined,
): ConciergeTask[] {
  if (!actorId) return [];
  return tasks.filter((task) => task.assigned_to === actorId);
}

export function canModifyConciergeTask(
  task: Pick<ConciergeTask, "assigned_by" | "assigned_by_role" | "can_manage">,
  actorId: string | null | undefined,
  actorRole: string | null | undefined,
) {
  if (!actorId || !actorRole) return false;
  if (typeof task.can_manage === "boolean") return task.can_manage;
  if (task.assigned_by === actorId) return true;
  if (actorRole === "ceo") return true;
  return canManageConciergeTaskCreatorRole(actorRole, task.assigned_by_role);
}

/**
 * Attaching files: the creator or a higher role, and the assignee of the task
 * (who documents its own work). The assignee removes only its own uploads.
 */
export function canAttachToConciergeTask(
  task: Pick<ConciergeTask, "assigned_to" | "assigned_by" | "assigned_by_role" | "can_manage">,
  actorId: string | null | undefined,
  actorRole: string | null | undefined,
) {
  return Boolean(
    actorId
    && (task.assigned_to === actorId || canModifyConciergeTask(task, actorId, actorRole)),
  );
}

export function canChangeConciergeTaskStatus(
  task: Pick<ConciergeTask, "assigned_to" | "assigned_by" | "assigned_by_role" | "can_manage">,
  actorId: string | null | undefined,
  actorRole: string | null | undefined,
) {
  return Boolean(
    actorId
    && (task.assigned_to === actorId || canModifyConciergeTask(task, actorId, actorRole)),
  );
}

export function availableConciergeTaskStatuses(
  task: Pick<ConciergeTask, "status" | "assigned_to" | "assigned_by" | "assigned_by_role" | "can_manage"> & { service_billing_locked?: boolean; order_checklist_closed?: boolean },
  actorId: string | null | undefined,
  actorRole: string | null | undefined,
): ConciergeTaskStatus[] {
  if (!canChangeConciergeTaskStatus(task, actorId, actorRole)) return [task.status];
  // A billed concierge service is not taken back to work (concierge QA B S2-2).
  if (task.status === "completed" && task.service_billing_locked) return [task.status];
  // A closed task of a cancelled or completed order's checklist stays closed
  // (server: order_checklist_closed, QA F05).
  if ((task.status === "completed" || task.status === "cancelled") && task.order_checklist_closed) {
    return [task.status];
  }
  const canReview = canModifyConciergeTask(task, actorId, actorRole);
  const transitions: Record<ConciergeTaskStatus, ConciergeTaskStatus[]> = canReview
    ? {
        open: ["in_progress", "on_hold", "cancelled"],
        in_progress: ["open", "on_hold", "review", "completed", "cancelled"],
        on_hold: ["in_progress", "open", "cancelled"],
        review: ["in_progress", "completed", "cancelled"],
        completed: ["in_progress"],
        cancelled: ["open"],
      }
    : {
        open: ["in_progress", "on_hold"],
        in_progress: ["on_hold", "review"],
        on_hold: ["in_progress"],
        review: ["in_progress"],
        completed: [],
        cancelled: [],
      };
  return [task.status, ...transitions[task.status]];
}

export function canDeleteConciergeTask(
  task: Pick<ConciergeTask, "status" | "comment_count" | "checklist_total" | "archived_at" | "assigned_by" | "assigned_by_role" | "can_manage"> & { attachment_count?: number; child_count?: number; workflow_checklist_item_id?: string | null },
  actorId: string | null | undefined,
  actorRole: string | null | undefined,
) {
  if (!canModifyConciergeTask(task, actorId, actorRole)
    || task.archived_at
    || (task.child_count ?? 0) > 0
    // A checklist task is closed as "not required" instead of deleted.
    || task.workflow_checklist_item_id) return false;
  // Concierge ownership comes from the creator, never from the assignee.
  if (actorRole === "concierge" && task.assigned_by === actorId) return true;
  return task.status === "open"
    && task.comment_count === 0
    && task.checklist_total === 0
    && (task.attachment_count ?? 0) === 0;
}

const TASK_PERMISSION_ERROR_PREFIX =
  "Only the task creator or a higher role can";
const TASK_STATUS_PERMISSION_ERROR =
  "Only the task assignee, creator, or a higher role can change task status";
const TASK_NOT_FOUND_ERROR = "Operational item not found";
const TASK_TRANSITION_ERROR = "Invalid task status transition";
const TASK_DELETE_ERROR = "Only an untouched open task can be deleted; cancel or archive it instead";
const TASK_ACCESS_ERROR = "Only the task assignee, creator, or a higher role can access this task";
const TASK_SERVICE_ERROR = "concierge_service_id must reference an assigned non-medical service";
const TASK_SERVICE_CONVERTED_ERROR = "Concierge service request already converted to a task";
/** The access refusal of comments, checklist and files (server since the project scope). */
const TASK_PROJECT_ACCESS_ERROR = "Only the task assignee, creator, project member, or a higher role can access this task";
const TASK_ATTACHMENT_PERMISSION_ERROR = "Only the task assignee, creator, or a higher role can change attachments";

/**
 * A checklist task that is still open can be closed as "not required": the
 * checklist item and the task are closed together and can be reopened on the
 * order page. Deleting it would leave the item open behind a dead task.
 * The order checklist is the order pipeline, which the concierge does not
 * open (403): it closes order work through the task itself.
 */
export function canMarkConciergeTaskNotRequired(
  task: Pick<ConciergeTask, "status" | "archived_at" | "assigned_by" | "assigned_by_role" | "can_manage" | "workflow_checklist_item_id" | "workflow_checklist_scope_type" | "workflow_checklist_scope_id">,
  actorId: string | null | undefined,
  actorRole: string | null | undefined,
) {
  const checklistRoles = task.workflow_checklist_scope_type === "patient"
    ? ["ceo", "patient_manager", "concierge"]
    : ["ceo", "patient_manager"];
  return Boolean(
    task.workflow_checklist_item_id
    && task.workflow_checklist_scope_id
    && !task.archived_at
    && task.status !== "completed"
    && task.status !== "cancelled"
    && checklistRoles.includes(actorRole ?? "")
    && canModifyConciergeTask(task, actorId, actorRole),
  );
}

export function conciergeTaskNotRequiredPath(
  task: Pick<ConciergeTask, "workflow_checklist_item_id" | "workflow_checklist_scope_type" | "workflow_checklist_scope_id">,
) {
  if (!task.workflow_checklist_item_id || !task.workflow_checklist_scope_id) return null;
  const scope = task.workflow_checklist_scope_type === "patient" ? "patients" : "orders";
  return `/${scope}/${task.workflow_checklist_scope_id}/workflow-checklist/${task.workflow_checklist_item_id}/not-required`;
}

const CHECKLIST_STEP_AUTHOR_ONLY_ERROR =
  "Only the step's author, the task creator or a higher role can edit or delete this checklist step";

/**
 * Whether the actor may rename or delete a checklist step (owner decision
 * 2026-11-12): its own steps always, the steps of others only as the task's
 * creator or a higher role. Every collaborator may tick a step.
 */
export function canEditConciergeChecklistItem(
  task: Pick<ConciergeTask, "assigned_by" | "assigned_by_role" | "can_manage">,
  item: Pick<ConciergeTaskChecklistItem, "created_by">,
  actorId: string | null | undefined,
  actorRole: string | null | undefined,
) {
  if (!actorId) return false;
  return item.created_by === actorId || canModifyConciergeTask(task, actorId, actorRole);
}

export function conciergeTaskErrorMessage(
  error: unknown,
  lang: "de" | "ru",
  fallback: string,
) {
  const message =
    error instanceof Error
      ? error.message
      : typeof error === "string"
        ? error
        : "";
  const code =
    error && typeof error === "object" && "body" in error
      ? (error as { body?: { code?: unknown } | null }).body?.code
      : undefined;

  if (code === "concierge_service_billed_reopen") {
    return lang === "ru"
      ? "Сервис этой задачи уже выставлен в счёт, поэтому её нельзя вернуть в работу. Сначала сторнируйте счёт или оформите кредит-ноту."
      : "Der Service dieser Aufgabe ist bereits abgerechnet; die Aufgabe kann nicht wieder in Arbeit genommen werden. Stornieren Sie zuerst die Rechnung oder erstellen Sie eine Gutschrift.";
  }
  if (code === "concierge_service_billed") {
    return lang === "ru"
      ? "Сервис этой задачи уже выставлен в счёт. Отменить его можно только со сторнированием счёта."
      : "Der Service dieser Aufgabe ist bereits abgerechnet. Er kann nur mit einer Rechnungsstornierung storniert werden.";
  }
  // Accounting approved a receipt of the task's service (QA 2026-12-08 T7-04).
  if (code === "concierge_service_receipt_posted") {
    return lang === "ru"
      ? "Бухгалтерия уже подтвердила чек этого сервиса: менять его стоимость и отменять сервис нельзя. Обратитесь в бухгалтерию, чтобы она сторнировала чек."
      : "Die Buchhaltung hat einen Beleg dieses Service bereits bestätigt: Die Kosten können nicht mehr geändert und der Service nicht storniert werden. Wenden Sie sich an die Buchhaltung, damit sie den Beleg storniert.";
  }
  // The task of a service that starts on a later day is not completed yet (QA C-3).
  if (code === "concierge_service_completion_before_start") {
    return lang === "ru"
      ? "Сервис этой задачи начинается позже: выполнить задачу можно не раньше дня начала сервиса."
      : "Der Service dieser Aufgabe beginnt später: Die Aufgabe kann erst ab dem Starttag des Service erledigt werden.";
  }
  if (code === "task_archived") {
    return lang === "ru"
      ? "Задача в архиве. Восстановите её, чтобы вносить изменения."
      : "Die Aufgabe ist archiviert. Stellen Sie sie wieder her, um sie zu ändern.";
  }
  if (code === "order_checklist_closed") {
    return lang === "ru"
      ? "Чек-лист завершённого или отменённого заказа закрыт: открыть эту задачу повторно нельзя."
      : "Die Checkliste eines abgeschlossenen oder stornierten Auftrags ist geschlossen; diese Aufgabe kann nicht erneut geöffnet werden.";
  }
  if (code === "translation_request_open") {
    return lang === "ru"
      ? "Сначала завершите или отмените связанный запрос на перевод в разделе «Запросы на перевод»."
      : "Schließen oder stornieren Sie zuerst die verknüpfte Übersetzungsanfrage unter „Übersetzungsanfragen“.";
  }
  if (code === "recommendation_active_task_exists") {
    return lang === "ru"
      ? "Для этой клинической рекомендации уже есть другая активная задача."
      : "Für diese klinische Empfehlung existiert bereits eine andere aktive Aufgabe.";
  }
  if (message === CHECKLIST_STEP_AUTHOR_ONLY_ERROR) {
    return lang === "ru"
      ? "Изменять и удалять этот пункт чек-листа может только его автор, автор задачи или сотрудник с более высокой ролью. Отметить пункт выполненным можно."
      : "Diesen Checklistenpunkt dürfen nur sein Verfasser, der Ersteller der Aufgabe oder eine höhere Rolle ändern oder löschen. Abhaken ist möglich.";
  }

  if (code === "workflow_checklist_task_delete") {
    return lang === "ru"
      ? "Эта задача выполняет пункт чек-листа заказа или пациента, поэтому её нельзя удалить. Отметьте её как «Не требуется» — пункт чек-листа закроется вместе с задачей."
      : "Diese Aufgabe gehört zu einem Checklistenpunkt des Auftrags oder Patienten und kann nicht gelöscht werden. Markieren Sie sie als „Nicht erforderlich“ – der Checklistenpunkt wird zusammen mit der Aufgabe geschlossen.";
  }

  if (message === TASK_STATUS_PERMISSION_ERROR) {
    return lang === "ru"
      ? "Статус задачи может менять исполнитель, автор или сотрудник с более высокой ролью."
      : "Den Aufgabenstatus dürfen der Zuständige, der Ersteller oder eine Person mit einer höheren Rolle ändern.";
  }

  if (message === TASK_NOT_FOUND_ERROR) {
    return lang === "ru"
      ? "Задача не найдена. Возможно, она была удалена или относится к старому рабочему процессу."
      : "Die Aufgabe wurde nicht gefunden. Sie wurde möglicherweise gelöscht oder gehört zu einem früheren Arbeitsablauf.";
  }

  if (message === TASK_TRANSITION_ERROR) {
    return lang === "ru"
      ? "Этот переход между статусами недоступен. Используйте следующий этап рабочего процесса."
      : "Dieser Statuswechsel ist nicht zulässig. Verwenden Sie den nächsten Schritt im Arbeitsablauf.";
  }

  if (message === TASK_DELETE_ERROR) {
    return lang === "ru"
      ? "Удалить можно только открытую задачу без комментариев, чек-листа, файлов, подзадач и событий."
      : "Nur eine offene Aufgabe ohne Kommentare, Checkliste, Dateien, Unteraufgaben und Termine kann gelöscht werden.";
  }

  if (message === "Delete subtasks and events before deleting this task") {
    return lang === "ru"
      ? "Сначала удалите подзадачи и связанные события. Чужие подзадачи может удалить только их автор или руководитель."
      : "Löschen Sie zuerst die Unteraufgaben und verknüpften Termine. Fremde Unteraufgaben dürfen nur deren Ersteller oder Vorgesetzte löschen.";
  }

  if (message === "Restore the archived task before deleting it") {
    return lang === "ru"
      ? "Перед удалением восстановите задачу из архива."
      : "Stellen Sie die Aufgabe vor dem Löschen aus dem Archiv wieder her.";
  }

  if (message === "Parent must be an active task" || message === "Parent task not found") {
    return lang === "ru" ? "Основная задача недоступна или уже завершена. Обновите список задач." : "Die übergeordnete Aufgabe ist nicht verfügbar oder bereits abgeschlossen. Aktualisieren Sie die Aufgabenliste.";
  }
  if (message === "No access to parent task") {
    return lang === "ru" ? "Нет доступа к основной задаче." : "Kein Zugriff auf die übergeordnete Aufgabe.";
  }
  if (message === "Task with children cannot be converted to an event") {
    return lang === "ru" ? "Задачу с подзадачами нельзя преобразовать в событие." : "Eine Aufgabe mit Unteraufgaben kann nicht in einen Termin umgewandelt werden.";
  }
  if (message === "due_at must be after starts_at" || message === "ends_at must be after starts_at") {
    return lang === "ru" ? "Окончание должно быть позже начала." : "Das Ende muss nach dem Beginn liegen.";
  }

  if (message === TASK_ACCESS_ERROR || message === TASK_PROJECT_ACCESS_ERROR || message === "Forbidden") {
    return lang === "ru"
      ? "У вас нет доступа к этой задаче."
      : "Sie haben keinen Zugriff auf diese Aufgabe.";
  }

  if (message === TASK_SERVICE_ERROR) {
    return lang === "ru"
      ? "Выбранный сервис не подходит для этой задачи. Выберите немедицинский сервис, назначенный текущему исполнителю."
      : "Der ausgewählte Service kann für diese Aufgabe nicht verwendet werden. Wählen Sie einen nicht-medizinischen Service, der der zuständigen Person zugewiesen ist.";
  }

  if (message === TASK_SERVICE_CONVERTED_ERROR) {
    return lang === "ru"
      ? "Этот запрос уже преобразован в задачу. Откройте созданную задачу в менеджере задач."
      : "Diese Anfrage wurde bereits in eine Aufgabe umgewandelt. Öffnen Sie die erstellte Aufgabe im Aufgabenmanager.";
  }

  if (message.startsWith(TASK_PERMISSION_ERROR_PREFIX)) {
    return lang === "ru"
      ? "Изменять задачу может только её автор или сотрудник с более высокой ролью."
      : "Nur der Ersteller oder eine Person mit einer höheren Rolle darf diese Aufgabe ändern.";
  }

  if (message === TASK_ATTACHMENT_PERMISSION_ERROR) {
    return lang === "ru"
      ? "Файлы задачи может менять исполнитель, автор или сотрудник с более высокой ролью."
      : "Die Dateien der Aufgabe dürfen der Zuständige, der Ersteller oder eine Person mit einer höheren Rolle ändern.";
  }

  // Any other refusal of the server is shown in the user's language, never
  // as the server's English text (QA 2026-11-12, B-01).
  const status =
    error && typeof error === "object" && "status" in error
      ? (error as { status?: unknown }).status
      : undefined;
  if (status === 403) {
    return lang === "ru"
      ? "У вас нет прав на это действие с задачей."
      : "Sie haben keine Berechtigung für diese Aktion an der Aufgabe.";
  }

  return message || fallback;
}

export type ConciergeTaskChecklistItem = {
  id: string;
  label: string;
  position: number;
  is_completed: boolean;
  completed_by: string | null;
  completed_by_name: string | null;
  completed_at: string | null;
  created_by: string;
  created_by_name: string;
  created_at: string;
  updated_at: string;
};

export type ConciergeTaskComment = {
  id: string;
  body: string;
  created_by: string;
  created_by_name: string;
  created_at: string;
  updated_at: string;
  edited_at: string | null;
};

export type ConciergeTaskHistoryEvent = {
  id: string;
  event_type: string;
  actor_id: string | null;
  actor_name: string | null;
  payload: Record<string, unknown>;
  created_at: string;
};

export type ConciergeTaskDetail = {
  item: ConciergeTask;
  checklist: ConciergeTaskChecklistItem[];
  comments: ConciergeTaskComment[];
  history: ConciergeTaskHistoryEvent[];
};

export type ConciergeTaskFilters = {
  query: string;
  assignee: string;
  status: string;
  priority: string;
  kind: string;
  audience: string;
  timing: "all" | "today" | "overdue" | "upcoming";
  archive: "active" | "archived" | "all";
};

export type ConciergeProviderTaxonomyNode = {
  id: string;
  code: string;
  name_de: string | null;
  name_ru: string | null;
};

export type ConciergeProvider = {
  id: string;
  name: string;
  provider_type: string;
  address_supplement?: string | null;
  address_street: string | null;
  address_zip?: string | null;
  address_city: string | null;
  address_country: string | null;
  phone: string | null;
  email: string | null;
  opening_hours: string | null;
  taxonomy_node_id: string | null;
  taxonomy_node: ConciergeProviderTaxonomyNode | null;
  taxonomy_path: ConciergeProviderTaxonomyNode[];
  internal_rating: number | null;
  avg_rating: number | null;
  rating_count: number;
  open_concierge_service_count: number;
  is_active: boolean;
};

export type ConciergeAgendaItem = {
  id: string;
  kind: "service" | "task" | "event";
  title: string;
  date: string;
  status: string;
  priority: string | null;
  patientName: string | null;
  providerId: string | null;
  address: string | null;
};

export type ConciergeRouteStop = {
  id: string;
  kind: "service" | "task" | "event";
  title: string;
  scheduledAt: string;
  address: string | null;
};

export type ConciergeRouteSegment = {
  url: string;
  stopIds: string[];
};

export type ConciergeRoutePlan = {
  segments: ConciergeRouteSegment[];
  missingAddressStopIds: string[];
  duplicateAddressStopIds: string[];
  tooLongStopIds: string[];
};

export type ConciergeProviderCategory = "all" | "restaurants" | "drivers" | "hotels" | "other";
export type ConciergeProviderTypeFilter = "all" | "medical" | "non_medical";

export const CONCIERGE_BOARD_COLUMNS = [
  { id: "planned", statuses: ["planned"] },
  { id: "booked", statuses: ["booked"] },
  { id: "confirmed", statuses: ["confirmed"] },
  { id: "in_service", statuses: ["in_service"] },
  { id: "completed", statuses: ["completed"] },
  { id: "cancelled", statuses: ["cancelled"] },
] as const;

export type ConciergeBoardColumnId = (typeof CONCIERGE_BOARD_COLUMNS)[number]["id"];

export type ConciergeWorkspaceStats = {
  active: number;
  today: number;
  overdue: number;
  readyForBilling: number;
};

const TERMINAL_STATUSES = new Set(["completed", "cancelled"]);

/**
 * The service statuses the current user may pick. The server derives them
 * from the rules of the service's task (the task is the single source of
 * truth: the assignee starts, the author or a higher role completes, cancels
 * and reopens); without that list the service lifecycle is the fallback.
 */
export function availableConciergeServiceStatuses(
  service: Pick<ConciergeService, "status"> & Partial<Pick<ConciergeService, "allowed_statuses">>,
  canReopen = false,
): ConciergeServiceStatus[] {
  if (service.allowed_statuses) {
    const allowed = service.allowed_statuses.filter((status): status is ConciergeServiceStatus =>
      (CONCIERGE_SERVICE_STATUSES as readonly string[]).includes(status),
    );
    return allowed.includes(service.status) ? allowed : [service.status, ...allowed];
  }
  const transitions: Record<ConciergeServiceStatus, ConciergeServiceStatus[]> = {
    planned: ["planned", "in_service", "cancelled"],
    booked: ["booked", "cancelled"],
    confirmed: ["confirmed", "in_service", "cancelled"],
    in_service: ["in_service", "completed", "cancelled"],
    completed: canReopen ? ["completed", "in_service"] : ["completed"],
    cancelled: canReopen ? ["cancelled", "planned"] : ["cancelled"],
  };
  return transitions[service.status];
}

/**
 * The status options of a service edit form: the current status plus the
 * moves the server accepts (booked and confirmed only through the provider
 * booking, reopening only for CEO and patient manager). An unknown status is
 * offered alone.
 */
export function conciergeServiceStatusOptions(
  current: string,
  canReopen: boolean,
  allowed?: readonly string[] | null,
): string[] {
  if (!(CONCIERGE_SERVICE_STATUSES as readonly string[]).includes(current)) return [current];
  return availableConciergeServiceStatuses(
    { status: current as ConciergeServiceStatus, allowed_statuses: allowed ? [...allowed] : undefined },
    canReopen,
  );
}

export const CONCIERGE_BILLING_STATUSES = ["draft", "ready", "billed", "settled", "waived"] as const;

/**
 * The billing options of a service form: the current status plus the moves
 * the server accepts (draft -> ready -> billed -> settled, waived only from
 * draft or ready; readiness follows the task).
 */
export function conciergeBillingStatusOptions(
  current: string,
  allowed?: readonly string[] | null,
): string[] {
  if (!allowed) return [...CONCIERGE_BILLING_STATUSES];
  return allowed.includes(current) ? [...allowed] : [current, ...allowed];
}

/** Longest service texts, as the server takes them (concierge_services.rs, QA T7-16). */
export const SERVICE_TEXT_MAX_LENGTH = {
  bookingReference: 160,
  vendor: 255,
  serviceNotes: 10_000,
  patientVisibleNote: 4_000,
  billingNotes: 4_000,
} as const;

/** The amounts of a billed or settled service are locked. */
export function isConciergeServiceFinancialLocked(
  service: Pick<ConciergeService, "billing_status"> & Partial<Pick<ConciergeService, "financial_locked">>,
): boolean {
  return service.financial_locked ?? (service.billing_status === "billed" || service.billing_status === "settled");
}

/** The appointment of a partner booking was cancelled; someone must keep or cancel it. */
export function conciergeServiceNeedsBookingDecision(
  service: Partial<Pick<ConciergeService, "booking_decision_required_at">>,
): boolean {
  return Boolean(service.booking_decision_required_at);
}

export function isConciergeKeyService(
  service: Pick<
    ConciergeService,
    "title" | "taxonomy_node_code" | "taxonomy_node_name_de" | "taxonomy_node_name_ru"
  >,
): boolean {
  const searchable = [
    service.title,
    service.taxonomy_node_code,
    service.taxonomy_node_name_de,
    service.taxonomy_node_name_ru,
  ]
    .filter(Boolean)
    .join(" ")
    .toLocaleLowerCase();
  return ["key", "schlüssel", "schluessel", "ключ"].some((marker) => searchable.includes(marker));
}
const PROVIDER_CATEGORY_CODES: Record<Exclude<ConciergeProviderCategory, "all" | "other">, readonly string[]> = {
  restaurants: ["nonmedical_restaurants", "nonmedical_cafe", "nonmedical_bars", "nonmedical_catering", "nonmedical_private_cook"],
  drivers: ["nonmedical_chauffeur", "nonmedical_car_rental", "nonmedical_ground_transport"],
  hotels: ["nonmedical_hotels", "nonmedical_private_accommodation"],
};

function validDate(value: string | null): Date | null {
  if (!value) return null;
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? null : date;
}

export function conciergeServiceCostVariance(service: ConciergeService): number | null {
  if (service.cost_estimate === null || service.actual_cost === null) return null;
  const plannedCost = Number(service.cost_estimate);
  const actualCost = Number(service.actual_cost);
  return Number.isFinite(plannedCost) && Number.isFinite(actualCost)
    ? actualCost - plannedCost
    : null;
}

export function isConciergeServiceOverdue(service: ConciergeService, now: Date): boolean {
  const startsAt = validDate(service.starts_at);
  return Boolean(startsAt && startsAt < now && !TERMINAL_STATUSES.has(service.status));
}

/** Whether two instants fall on the same Berlin calendar day. */
function isSameAppDay(left: Date, right: Date): boolean {
  return appDateKey(left) === appDateKey(right);
}

export function isConciergeServiceToday(service: ConciergeService, now: Date): boolean {
  const startsAt = validDate(service.starts_at);
  return Boolean(startsAt && isSameAppDay(startsAt, now));
}

export function isConciergeTaskOverdue(task: ConciergeTask, now: Date): boolean {
  const dueAt = validDate(task.kind === "event" ? task.ends_at ?? task.starts_at : task.due_at);
  return Boolean(dueAt && dueAt < now && !TERMINAL_STATUSES.has(task.status));
}

export function isConciergeTaskActive(task: ConciergeTask): boolean {
  return !TERMINAL_STATUSES.has(task.status);
}

export function nextConciergeTaskStatus(status: string): "in_progress" | "review" | null {
  if (status === "open") return "in_progress";
  if (status === "in_progress") return "review";
  return null;
}

export function conciergeTaskDisplayTitle(task: ConciergeTask, lang: "de" | "ru"): string {
  return localizeTaskTitle(task.title, lang);
}

/**
 * Short human code of a task. The first 8 characters alone are not unique:
 * seeded and imported ids share their prefix (all demo tasks read
 * TASK-12900000), so the code keeps the start and the end of the id.
 */
export function conciergeTaskCode(task: Pick<ConciergeTask, "id">): string {
  const compactId = task.id.replace(/[^a-z0-9]/gi, "").toUpperCase();
  if (compactId.length <= 12) return `TASK-${compactId}`;
  return `TASK-${compactId.slice(0, 4)}-${compactId.slice(-8)}`;
}

export function conciergeWorkspaceStats(
  services: ConciergeService[],
  now: Date,
): ConciergeWorkspaceStats {
  return services.reduce<ConciergeWorkspaceStats>(
    (stats, service) => {
      if (!TERMINAL_STATUSES.has(service.status)) stats.active += 1;
      if (isConciergeServiceToday(service, now)) stats.today += 1;
      if (isConciergeServiceOverdue(service, now)) stats.overdue += 1;
      if (service.billing_status === "ready") stats.readyForBilling += 1;
      return stats;
    },
    { active: 0, today: 0, overdue: 0, readyForBilling: 0 },
  );
}

export function conciergeServiceColumn(service: ConciergeService): ConciergeBoardColumnId {
  const match = CONCIERGE_BOARD_COLUMNS.find((column) =>
    (column.statuses as readonly string[]).includes(service.status),
  );
  return match?.id ?? "planned";
}

export function nextConciergeServiceStatus(status: string): ConciergeServiceStatus | null {
  switch (status) {
    case "confirmed":
      return "in_service";
    case "in_service":
      return "completed";
    default:
      return null;
  }
}

export function nextConciergeKeyActions(
  status: ConciergeKeyAction | null,
): ConciergeKeyAction[] {
  switch (status) {
    case null:
    case "returned":
      return ["received"];
    case "received":
      return ["stored", "handed_over", "returned"];
    case "stored":
      return ["handed_over", "returned"];
    case "handed_over":
      return ["returned"];
  }
}

export function conciergeServiceTaxonomyLabel(
  service: ConciergeService,
  lang: "de" | "ru",
): string {
  return lang === "ru"
    ? service.taxonomy_node_name_ru ||
        service.taxonomy_node_name_de ||
        service.taxonomy_node_code ||
        ""
    : service.taxonomy_node_name_de ||
        service.taxonomy_node_name_ru ||
        service.taxonomy_node_code ||
        "";
}

export function conciergeServiceDisplayTitle(
  service: ConciergeService,
  lang: "de" | "ru",
): string {
  // The server replaces the title of a service tied to a medical appointment
  // or provider with an English placeholder for roles that may not see it.
  if (service.appointment_id || service.title_redacted) {
    return conciergeServiceTaxonomyLabel(service, lang) ||
      (lang === "ru" ? "Сервисный запрос" : "Serviceanfrage");
  }
  return service.title;
}

export function filterConciergeServices(
  services: ConciergeService[],
  query: string,
): ConciergeService[] {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return services;

  return services.filter((service) =>
    [
      service.appointment_id ? null : service.title,
      service.patient_name,
      service.patient_pid,
      service.appointment_id ? null : service.provider_name,
      service.vendor_name,
      service.vendor_contact,
      service.service_address,
      service.booking_reference,
      service.taxonomy_node_code,
      service.taxonomy_node_name_de,
      service.taxonomy_node_name_ru,
    ].some((value) => value?.toLocaleLowerCase().includes(needle)),
  );
}

/** Services without a task yet; the calendar and map show the converted ones as their tasks. */
export function unconvertedConciergeServices(services: ConciergeService[]): ConciergeService[] {
  return services.filter((service) => !service.linked_task_id);
}

export function sortConciergeServices(services: ConciergeService[]): ConciergeService[] {
  return [...services].sort((left, right) => {
    const leftDate = validDate(left.starts_at)?.getTime() ?? Number.POSITIVE_INFINITY;
    const rightDate = validDate(right.starts_at)?.getTime() ?? Number.POSITIVE_INFINITY;
    if (leftDate !== rightDate) return leftDate - rightDate;
    return left.created_at.localeCompare(right.created_at);
  });
}

export function sortConciergeTasks(tasks: ConciergeTask[]): ConciergeTask[] {
  const priorityOrder: Record<string, number> = { urgent: 0, high: 1, normal: 2, low: 3 };
  return [...tasks].sort((left, right) => {
    const leftTerminal = TERMINAL_STATUSES.has(left.status) ? 1 : 0;
    const rightTerminal = TERMINAL_STATUSES.has(right.status) ? 1 : 0;
    if (leftTerminal !== rightTerminal) return leftTerminal - rightTerminal;
    const priorityDelta = (priorityOrder[left.priority] ?? 4) - (priorityOrder[right.priority] ?? 4);
    if (priorityDelta !== 0) return priorityDelta;
    const leftDate = validDate(left.kind === "event" ? left.starts_at : left.due_at)?.getTime() ?? Number.POSITIVE_INFINITY;
    const rightDate = validDate(right.kind === "event" ? right.starts_at : right.due_at)?.getTime() ?? Number.POSITIVE_INFINITY;
    if (leftDate !== rightDate) return leftDate - rightDate;
    return right.created_at.localeCompare(left.created_at);
  });
}

export function conciergeTaskScheduledAt(task: ConciergeTask): Date | null {
  return validDate(task.kind === "event" ? task.starts_at : task.due_at);
}

/** Planned dates, not creation/completion timestamps. Tasks keep due_at as their deadline. */
export function conciergeTaskInterval(task: Pick<ConciergeTask, "kind" | "starts_at" | "ends_at" | "due_at">) {
  return { start: validDate(task.starts_at), end: validDate(task.kind === "event" ? task.ends_at : task.due_at) };
}

export const COMPLETED_TASK_VISIBLE_DAYS = 7;

export function isConciergeTaskPastCompletedVisibility(
  task: Pick<ConciergeTask, "status" | "completed_at">,
  now: Date,
) {
  const completedAt = validDate(task.completed_at);
  return task.status === "completed" && completedAt !== null
    && now.getTime() - completedAt.getTime() >= COMPLETED_TASK_VISIBLE_DAYS * 24 * 60 * 60 * 1000;
}

export function filterConciergeTasks(
  tasks: ConciergeTask[],
  filters: ConciergeTaskFilters,
  now: Date,
): ConciergeTask[] {
  const query = filters.query.trim().toLocaleLowerCase();
  return tasks.filter((task) => {
    if (filters.archive === "active" && task.archived_at) return false;
    if (filters.archive === "archived" && !task.archived_at) return false;
    // Hide old completions only in the everyday view. Explicit history/status
    // filters and search keep them discoverable without changing the record.
    if (filters.archive === "active" && filters.status === "all" && !query
      && isConciergeTaskPastCompletedVisibility(task, now)) return false;
    if (filters.assignee !== "all" && task.assigned_to !== filters.assignee) return false;
    if (filters.status !== "all" && task.status !== filters.status) return false;
    if (filters.priority !== "all" && task.priority !== filters.priority) return false;
    if (filters.kind !== "all" && task.kind !== filters.kind) return false;
    if (filters.audience !== "all" && task.task_audience !== filters.audience) return false;
    if (query && ![
      conciergeTaskCode(task),
      task.title,
      task.note,
      localizeTaskTitle(task.title, "de"),
      localizeTaskTitle(task.title, "ru"),
      localizeTaskNote(task.note, "de"),
      localizeTaskNote(task.note, "ru"),
      task.location,
      task.assigned_to_name,
      task.assigned_by_name,
      task.patient_name,
      task.provider_name,
      task.project_name,
      task.external_assignee_name,
      task.external_assignee_phone,
      task.external_assignee_email,
    ].some((value) => value?.toLocaleLowerCase().includes(query))) return false;
    const scheduled = conciergeTaskScheduledAt(task);
    if (filters.timing === "overdue" && !isConciergeTaskOverdue(task, now)) return false;
    if (filters.timing === "today") {
      if (!scheduled || !isSameAppDay(scheduled, now)) return false;
    }
    if (filters.timing === "upcoming") {
      if (!scheduled || scheduled < now || TERMINAL_STATUSES.has(task.status)) return false;
    }
    return true;
  });
}

export function conciergeTaskWorkload(
  tasks: ConciergeTask[],
  assignees: ConciergeAssignee[],
  now: Date,
) {
  return assignees.map((assignee) => {
    const assigned = tasks.filter((task) => task.assigned_to === assignee.id);
    return {
      assignee,
      active: assigned.filter(isConciergeTaskActive).length,
      overdue: assigned.filter((task) => isConciergeTaskOverdue(task, now)).length,
      today: assigned.filter((task) => {
        const scheduled = conciergeTaskScheduledAt(task);
        return Boolean(
          scheduled
          && isSameAppDay(scheduled, now)
          && isConciergeTaskActive(task)
        );
      }).length,
    };
  });
}

/** The partner's postal address as one line, postal code before the city (QA T7-15). */
export function conciergeProviderAddress(provider: ConciergeProvider | null | undefined): string {
  if (!provider) return "";
  const city = [provider.address_zip, provider.address_city]
    .map((part) => part?.trim())
    .filter(Boolean)
    .join(" ");
  return [provider.address_supplement, provider.address_street, city, provider.address_country]
    .map((part) => part?.trim())
    .filter(Boolean)
    .join(", ");
}

export function googleMapsSearchUrl(address: string): string | null {
  const query = address.trim();
  return query
    ? `https://www.google.com/maps/search/?api=1&query=${encodeURIComponent(query)}`
    : null;
}

export function googleMapsDirectionsUrl(address: string): string | null {
  const destination = address.trim();
  return destination
    ? `https://www.google.com/maps/dir/?api=1&destination=${encodeURIComponent(destination)}&travelmode=driving`
    : null;
}

const GOOGLE_MAPS_ROUTE_MAX_STOPS = 9;
const GOOGLE_MAPS_ROUTE_MAX_URL_LENGTH = 1_900;

function normalizedRouteAddress(address: string) {
  return address.trim().replace(/\s+/g, " ").toLocaleLowerCase();
}

function googleMapsRouteUrl(addresses: string[], origin?: string): string | null {
  if (addresses.length === 0) return null;
  const params = new URLSearchParams({
    api: "1",
    destination: addresses.at(-1) ?? "",
    travelmode: "driving",
  });
  if (origin) params.set("origin", origin);
  if (addresses.length > 1) params.set("waypoints", addresses.slice(0, -1).join("|"));
  return `https://www.google.com/maps/dir/?${params.toString()}`;
}

export function buildGoogleMapsRoutePlan(
  stops: ConciergeRouteStop[],
  maxStops = GOOGLE_MAPS_ROUTE_MAX_STOPS,
  maxUrlLength = GOOGLE_MAPS_ROUTE_MAX_URL_LENGTH,
): ConciergeRoutePlan {
  const missingAddressStopIds: string[] = [];
  const duplicateAddressStopIds: string[] = [];
  const tooLongStopIds: string[] = [];
  const seenAddresses = new Set<string>();
  const routable: Array<{ id: string; address: string }> = [];

  for (const stop of stops) {
    const address = stop.address?.trim() ?? "";
    if (!address) {
      missingAddressStopIds.push(stop.id);
      continue;
    }
    const key = normalizedRouteAddress(address);
    if (seenAddresses.has(key)) {
      duplicateAddressStopIds.push(stop.id);
      continue;
    }
    seenAddresses.add(key);
    routable.push({ id: stop.id, address });
  }

  const safeMaxStops = Math.max(1, Math.min(GOOGLE_MAPS_ROUTE_MAX_STOPS, maxStops));
  const safeMaxUrlLength = Math.max(256, maxUrlLength);
  const segments: ConciergeRouteSegment[] = [];
  let index = 0;
  let previousDestination: string | undefined;

  while (index < routable.length) {
    const segmentStops: Array<{ id: string; address: string }> = [];
    while (index < routable.length && segmentStops.length < safeMaxStops) {
      const candidate = [...segmentStops, routable[index]];
      const candidateUrl = googleMapsRouteUrl(
        candidate.map((stop) => stop.address),
        previousDestination,
      );
      if (!candidateUrl || candidateUrl.length > safeMaxUrlLength) {
        if (segmentStops.length === 0) {
          tooLongStopIds.push(routable[index].id);
          index += 1;
        }
        break;
      }
      segmentStops.push(routable[index]);
      index += 1;
    }

    if (segmentStops.length === 0) continue;
    const url = googleMapsRouteUrl(
      segmentStops.map((stop) => stop.address),
      previousDestination,
    );
    if (!url) continue;
    segments.push({ url, stopIds: segmentStops.map((stop) => stop.id) });
    previousDestination = segmentStops.at(-1)?.address;
  }

  return {
    segments,
    missingAddressStopIds,
    duplicateAddressStopIds,
    tooLongStopIds,
  };
}

export function conciergePartnerPhoneUrl(phone: string | null | undefined): string | null {
  const normalized = phone?.trim().replace(/[^\d+*#,;]/g, "") ?? "";
  return normalized ? `tel:${normalized}` : null;
}

export function conciergePartnerEmailUrl(email: string | null | undefined): string | null {
  const normalized = email?.trim() ?? "";
  if (!normalized || /[\s\r\n]/.test(normalized) || !normalized.includes("@")) return null;
  return `mailto:${normalized}`;
}

export function conciergeProviderTaxonomyLabel(
  provider: ConciergeProvider,
  lang: "de" | "ru",
): string {
  const node = provider.taxonomy_node ?? provider.taxonomy_path.at(-1) ?? null;
  if (!node) return "";
  return lang === "ru"
    ? node.name_ru || node.name_de || node.code
    : node.name_de || node.name_ru || node.code;
}

export function conciergeProviderCategory(provider: ConciergeProvider): ConciergeProviderCategory {
  const codes = new Set(
    [provider.taxonomy_node?.code, ...provider.taxonomy_path.map((node) => node.code)].filter(Boolean),
  );
  for (const [category, categoryCodes] of Object.entries(PROVIDER_CATEGORY_CODES)) {
    if (categoryCodes.some((code) => codes.has(code))) {
      return category as Exclude<ConciergeProviderCategory, "all" | "other">;
    }
  }
  return "other";
}

export function filterConciergeProviders(
  providers: ConciergeProvider[],
  category: ConciergeProviderCategory,
  query: string,
  providerType: ConciergeProviderTypeFilter = "all",
): ConciergeProvider[] {
  const needle = query.trim().toLocaleLowerCase();
  return providers.filter((provider) => {
    if (providerType !== "all" && provider.provider_type !== providerType) return false;
    if (category !== "all" && conciergeProviderCategory(provider) !== category) return false;
    if (!needle) return true;
    return [
      provider.name,
      provider.address_supplement,
      provider.address_street,
      provider.address_city,
      provider.address_country,
      provider.phone,
      provider.email,
      provider.taxonomy_node?.code,
      provider.taxonomy_node?.name_de,
      provider.taxonomy_node?.name_ru,
    ].some((value) => value?.toLocaleLowerCase().includes(needle));
  });
}

export function sortConciergeProviders(providers: ConciergeProvider[]): ConciergeProvider[] {
  return [...providers].sort((left, right) => {
    const ratingDelta = (right.internal_rating ?? right.avg_rating ?? -1) -
      (left.internal_rating ?? left.avg_rating ?? -1);
    if (ratingDelta !== 0) return ratingDelta;
    const activityDelta = right.open_concierge_service_count - left.open_concierge_service_count;
    if (activityDelta !== 0) return activityDelta;
    return left.name.localeCompare(right.name);
  });
}

export function eligibleConciergeServicesForProvider(
  services: ConciergeService[],
  providerId: string,
): ConciergeService[] {
  return sortConciergeServices(
    services.filter(
      (service) =>
        ["planned", "booked"].includes(service.status) &&
        (service.provider_id === null || service.provider_id === providerId),
    ),
  );
}

export function conciergeServiceRouteAddress(
  service: ConciergeService,
  provider: ConciergeProvider | null | undefined,
): string | null {
  const serviceAddress = service.service_address?.trim();
  return serviceAddress || conciergeProviderAddress(provider);
}

function localDateKey(value: string): string | null {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return null;
  return appDateKey(date);
}

export function buildConciergeRouteStops(
  services: ConciergeService[],
  tasks: ConciergeTask[],
  providersById: Map<string, ConciergeProvider>,
  dateKey: string,
  lang: "de" | "ru" = "de",
): ConciergeRouteStop[] {
  const stops: ConciergeRouteStop[] = [];
  for (const service of services) {
    if (
      !service.starts_at ||
      localDateKey(service.starts_at) !== dateKey ||
      ["completed", "cancelled"].includes(service.status)
    ) continue;
    stops.push({
      id: `service:${service.id}`,
      kind: "service",
      title: conciergeServiceDisplayTitle(service, lang),
      scheduledAt: service.starts_at,
      address: conciergeServiceRouteAddress(
        service,
        service.provider_id ? providersById.get(service.provider_id) : null,
      ) || null,
    });
  }
  for (const task of tasks) {
    const scheduledAt = task.kind === "event" ? task.starts_at : task.due_at;
    if (!scheduledAt || localDateKey(scheduledAt) !== dateKey || !isConciergeTaskActive(task)) {
      continue;
    }
    stops.push({
      id: `${task.kind}:${task.id}`,
      kind: task.kind,
      title: conciergeTaskDisplayTitle(task, lang),
      scheduledAt,
      address: task.location?.trim() || null,
    });
  }
  return stops.sort((left, right) =>
    left.scheduledAt.localeCompare(right.scheduledAt) || left.id.localeCompare(right.id),
  );
}

export function buildConciergeAgenda(
  services: ConciergeService[],
  tasks: ConciergeTask[],
  patientNames: Map<string, string> = new Map(),
  lang: "de" | "ru" = "de",
): ConciergeAgendaItem[] {
  const items: ConciergeAgendaItem[] = [];
  for (const service of services) {
    if (!service.starts_at || TERMINAL_STATUSES.has(service.status)) continue;
    items.push({
      id: service.id,
      kind: "service",
      title: conciergeServiceDisplayTitle(service, lang),
      date: service.starts_at,
      status: service.status,
      priority: null,
      patientName: service.patient_name,
      providerId: service.provider_id,
      address: service.service_address,
    });
  }
  for (const task of tasks) {
    const scheduledAt = task.kind === "event" ? task.starts_at : task.due_at;
    if (!scheduledAt || !isConciergeTaskActive(task)) continue;
    items.push({
      id: task.id,
      kind: task.kind,
      title: conciergeTaskDisplayTitle(task, lang),
      date: scheduledAt,
      status: task.status,
      priority: task.priority,
      patientName:
        task.patient_name ??
        (task.patient_id ? patientNames.get(task.patient_id) ?? null : null),
      providerId: null,
      address: task.location,
    });
  }
  return items.sort((left, right) => left.date.localeCompare(right.date));
}
