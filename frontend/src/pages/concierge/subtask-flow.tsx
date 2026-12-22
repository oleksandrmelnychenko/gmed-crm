import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { apiFetch, clearApiCache } from "@/lib/api";
import type { Lang } from "@/lib/i18n";
import { localizeTaskTitle } from "@/lib/task-labels";

import {
  availableConciergeTaskStatuses,
  type ConciergeTask,
  type ConciergeTaskDetail,
} from "./model";

const copy = {
  de: {
    closeTitle: "Offene Unteraufgaben",
    closeMessage: (title: string, count: number, action: ParentCloseAction) =>
      `„${title}“ hat noch ${count} offene Unteraufgabe(n) oder Termin(e). Sollen sie beim ${action === "archive" ? "Archivieren" : action === "cancel" ? "Stornieren" : "Abschließen"} ebenfalls geschlossen werden?`,
    skipped: (count: number) =>
      `${count} Unteraufgabe(n) bleiben offen: nur ihr Ersteller oder eine höhere Rolle darf sie schließen.`,
    closeAll: "Alle schließen",
    keepOpen: "Offen lassen",
    cancel: "Abbrechen",
    suggestTitle: "Alle Unteraufgaben erledigt",
    suggestMessage: (title: string) =>
      `Alle Unteraufgaben und Termine von „${title}“ sind erledigt. Möchten Sie die übergeordnete Aufgabe jetzt abschließen?`,
    suggestOpen: "Aufgabe öffnen",
    suggestComplete: "Aufgabe abschließen",
    later: "Später",
    checklistTitle: "Offene Checklistenpunkte",
    checklistMessage: (title: string, open: number, total: number) =>
      `„${title}“ hat noch ${open} von ${total} offenen Checklistenpunkt(en). Die Aufgabe trotzdem abschließen?`,
    checklistConfirm: "Trotzdem abschließen",
  },
  ru: {
    closeTitle: "Открытые подзадачи",
    closeMessage: (title: string, count: number, action: ParentCloseAction) =>
      `У задачи «${title}» остаются открытыми подзадачи или события: ${count}. Закрыть их вместе с ${action === "archive" ? "переносом задачи в архив" : action === "cancel" ? "отменой задачи" : "завершением задачи"}?`,
    skipped: (count: number) =>
      `Подзадачи остались открытыми (${count}): закрыть их может только автор или вышестоящая роль.`,
    closeAll: "Закрыть все",
    keepOpen: "Оставить открытыми",
    cancel: "Отмена",
    suggestTitle: "Все подзадачи выполнены",
    suggestMessage: (title: string) =>
      `Все подзадачи и события задачи «${title}» выполнены. Завершить основную задачу сейчас?`,
    suggestOpen: "Открыть задачу",
    suggestComplete: "Завершить задачу",
    later: "Позже",
    checklistTitle: "Открытые пункты чек-листа",
    checklistMessage: (title: string, open: number, total: number) =>
      `В задаче «${title}» не выполнено пунктов чек-листа: ${open} из ${total}. Всё равно завершить задачу?`,
    checklistConfirm: "Всё равно завершить",
  },
} as const;

export function openChecklistCount(task: Pick<ConciergeTask, "checklist_total" | "checklist_completed">) {
  return Math.max(0, (task.checklist_total ?? 0) - (task.checklist_completed ?? 0));
}

export function needsOpenChecklistConfirmation(
  task: Pick<ConciergeTask, "status" | "checklist_total" | "checklist_completed">,
  status: string,
) {
  return status === "completed" && task.status !== "completed" && openChecklistCount(task) > 0;
}

export type OpenChecklistRequest = {
  task: ConciergeTask;
  run: () => Promise<unknown> | unknown;
};

export function OpenChecklistCompletionDialog({
  request,
  lang,
  onDone,
  onCancel,
}: {
  request: OpenChecklistRequest | null;
  lang: Lang;
  onDone: () => void;
  onCancel?: () => void;
}) {
  const labels = copy[lang];
  return (
    <DirtyDismissConfirmDialog
      open={Boolean(request)}
      title={labels.checklistTitle}
      message={request
        ? labels.checklistMessage(
          localizeTaskTitle(request.task.title, lang),
          openChecklistCount(request.task),
          request.task.checklist_total,
        )
        : ""}
      cancelLabel={labels.cancel}
      confirmLabel={labels.checklistConfirm}
      onCancel={onCancel ?? onDone}
      onConfirm={() => {
        if (!request) return;
        onDone();
        void request.run();
      }}
    />
  );
}

export type ParentCloseAction = "complete" | "cancel" | "archive";

export function subtaskCloseStatus(status: string): "completed" | "cancelled" | null {
  return status === "completed" || status === "cancelled" ? status : null;
}

export async function closeOpenSubtasks(taskId: string, status: "completed" | "cancelled") {
  const result = await apiFetch<{ closed_count: number; skipped_count?: number }>(
    `/concierge-operational-items/${taskId}/close-children`,
    { method: "POST", body: JSON.stringify({ status }) },
  );
  clearApiCache("/concierge-operational-items");
  return result;
}

export function skippedSubtasksNotice(
  result: { skipped_count?: number } | null | undefined,
  lang: Lang,
): string | null {
  const skipped = result?.skipped_count ?? 0;
  return skipped > 0 ? copy[lang].skipped(skipped) : null;
}

export type ParentCloseRequest = {
  task: ConciergeTask;
  openCount: number;
  archive: boolean;
  status?: "completed" | "cancelled";
  run: (closeChildren: boolean) => Promise<void>;
};

function parentCloseAction(request: ParentCloseRequest): ParentCloseAction {
  if (request.archive) return "archive";
  return request.status === "cancelled" ? "cancel" : "complete";
}

export function ParentCloseChoiceDialog({
  request,
  lang,
  onDone,
  onCancel,
}: {
  request: ParentCloseRequest | null;
  lang: Lang;
  onDone: () => void;
  onCancel?: () => void;
}) {
  const labels = copy[lang];
  const choose = (closeChildren: boolean) => {
    if (!request) return;
    onDone();
    void request.run(closeChildren);
  };
  return (
    <DirtyDismissConfirmDialog
      open={Boolean(request)}
      title={labels.closeTitle}
      message={request ? labels.closeMessage(localizeTaskTitle(request.task.title, lang), request.openCount, parentCloseAction(request)) : ""}
      cancelLabel={labels.cancel}
      confirmLabel={labels.keepOpen}
      saveLabel={labels.closeAll}
      onCancel={onCancel ?? onDone}
      onConfirm={() => choose(false)}
      onSave={() => choose(true)}
    />
  );
}

export type ParentCompletionSuggestion = {
  parent: ConciergeTask;
  canComplete: boolean;
};

export async function completableParentAfterChild(
  child: Pick<ConciergeTask, "parent_task_id">,
  actorId: string | null | undefined,
  actorRole: string | null | undefined,
): Promise<ParentCompletionSuggestion | null> {
  if (!child.parent_task_id) return null;
  try {
    const detail = await apiFetch<ConciergeTaskDetail>(
      `/concierge-operational-items/${child.parent_task_id}`,
      { forceFresh: true },
    );
    const parent = detail.item;
    if (
      parent.archived_at
      || parent.status === "completed"
      || parent.status === "cancelled"
      || (parent.child_open_count ?? 0) > 0
    ) {
      return null;
    }
    return { parent, canComplete: parentCompletionPath(parent, actorId, actorRole) !== null };
  } catch {
    return null;
  }
}

export function parentCompletionPath(
  parent: Pick<ConciergeTask, "status" | "assigned_to" | "assigned_by" | "assigned_by_role" | "can_manage">,
  actorId: string | null | undefined,
  actorRole: string | null | undefined,
): Array<"in_progress" | "completed"> | null {
  const direct = availableConciergeTaskStatuses(parent, actorId, actorRole);
  if (direct.includes("completed")) return ["completed"];
  if (!direct.includes("in_progress")) return null;
  const afterStart = availableConciergeTaskStatuses(
    { ...parent, status: "in_progress" },
    actorId,
    actorRole,
  );
  return afterStart.includes("completed") ? ["in_progress", "completed"] : null;
}

type TickedTask = Pick<ConciergeTask, "status" | "assigned_to" | "assigned_by" | "assigned_by_role" | "can_manage">;

/**
 * The steps one tick in the subtask list stands for: done, or handed over for
 * review where only the author may close the task. A second tick takes it back.
 */
export function subtaskTickPath(
  task: TickedTask,
  actorId: string | null | undefined,
  actorRole: string | null | undefined,
): Array<"in_progress" | "completed" | "review"> | null {
  const direct = availableConciergeTaskStatuses(task, actorId, actorRole);
  if (task.status === "completed" || task.status === "review") {
    return direct.includes("in_progress") ? ["in_progress"] : null;
  }
  const completion = parentCompletionPath(task, actorId, actorRole);
  if (completion) return completion;
  if (direct.includes("review")) return ["review"];
  if (!direct.includes("in_progress")) return null;
  return availableConciergeTaskStatuses({ ...task, status: "in_progress" }, actorId, actorRole).includes("review")
    ? ["in_progress", "review"]
    : null;
}

export async function tickSubtask(
  task: ConciergeTask,
  actorId: string | null | undefined,
  actorRole: string | null | undefined,
): Promise<ConciergeTask> {
  return walkTaskStatuses(task, subtaskTickPath(task, actorId, actorRole));
}

export async function completeParentTask(
  parent: ConciergeTask,
  actorId: string | null | undefined,
  actorRole: string | null | undefined,
): Promise<ConciergeTask> {
  return walkTaskStatuses(parent, parentCompletionPath(parent, actorId, actorRole));
}

async function walkTaskStatuses(task: ConciergeTask, steps: string[] | null): Promise<ConciergeTask> {
  if (!steps) throw new Error("Invalid task status transition");
  let current = task;
  for (const status of steps) {
    current = await apiFetch<ConciergeTask>(`/concierge-operational-items/${current.id}/status`, {
      method: "POST",
      body: JSON.stringify({ expected_updated_at: current.updated_at, status }),
    });
  }
  clearApiCache("/concierge-operational-items");
  return current;
}

export function ParentCompletionSuggestionDialog({
  suggestion,
  lang,
  onOpenParent,
  onComplete,
  onDone,
}: {
  suggestion: ParentCompletionSuggestion | null;
  lang: Lang;
  onOpenParent?: (parent: ConciergeTask) => void;
  onComplete: (parent: ConciergeTask) => void;
  onDone: () => void;
}) {
  const labels = copy[lang];
  const parent = suggestion?.parent ?? null;
  const canComplete = Boolean(suggestion?.canComplete);
  const complete = () => {
    onDone();
    if (parent) onComplete(parent);
  };
  const openParent = () => {
    onDone();
    if (parent && onOpenParent) onOpenParent(parent);
  };
  const opensParent = Boolean(onOpenParent);
  return (
    <DirtyDismissConfirmDialog
      open={Boolean(parent) && (canComplete || opensParent)}
      title={labels.suggestTitle}
      message={parent ? labels.suggestMessage(localizeTaskTitle(parent.title, lang)) : ""}
      cancelLabel={labels.later}
      confirmLabel={opensParent ? labels.suggestOpen : labels.suggestComplete}
      saveLabel={opensParent && canComplete ? labels.suggestComplete : undefined}
      onCancel={onDone}
      onConfirm={opensParent ? openParent : complete}
      onSave={opensParent && canComplete ? complete : undefined}
    />
  );
}
