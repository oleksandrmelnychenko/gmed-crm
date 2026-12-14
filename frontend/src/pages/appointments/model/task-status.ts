import {
  availableConciergeTaskStatuses,
  type ConciergeTaskStatus,
} from "@/pages/concierge/model";

import type { TaskEntry } from "./types";

const KNOWN_STATUSES: readonly ConciergeTaskStatus[] = [
  "open",
  "in_progress",
  "on_hold",
  "review",
  "completed",
  "cancelled",
];

function isKnownStatus(value: string): value is ConciergeTaskStatus {
  return (KNOWN_STATUSES as readonly string[]).includes(value);
}

export function appointmentTaskStatusOptions(
  task: Pick<
    TaskEntry,
    "status" | "assigned_to" | "assigned_by" | "assigned_by_role" | "archived_at"
  >,
  actorId: string | null | undefined,
  actorRole: string | null | undefined,
): string[] {
  if (!isKnownStatus(task.status) || task.archived_at) return [task.status];
  return availableConciergeTaskStatuses(
    {
      status: task.status,
      assigned_to: task.assigned_to,
      assigned_by: task.assigned_by,
      assigned_by_role: task.assigned_by_role ?? null,
    },
    actorId,
    actorRole,
  );
}

export function appointmentTaskStatusRequest(task: Pick<TaskEntry, "id" | "updated_at">, status: string) {
  return {
    path: `/concierge-operational-items/${task.id}/status`,
    body: { expected_updated_at: task.updated_at, status },
  };
}
