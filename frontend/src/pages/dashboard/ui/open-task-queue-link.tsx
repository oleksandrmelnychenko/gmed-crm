import { useCallback, useEffect, useState } from "react";
import { ListChecks, LoaderCircle } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { apiFetch } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import {
  isConciergeTaskActive,
  TASK_MANAGER_ROLES,
  type ConciergeTask,
} from "@/pages/concierge/model";

const TASK_EVENTS = [
  "concierge_operational_item.created",
  "concierge_operational_item.updated",
  "concierge_operational_item.deleted",
  "concierge_operational_item.archived",
  "concierge_operational_item.restored",
  "task.created",
  "task.status_changed",
  "workflow_checklist_item.created",
  "workflow_checklist_item.completed",
  "workflow_checklist_item.updated",
] as const;

export function openAssignedTaskCount(tasks: ConciergeTask[]) {
  return tasks.filter((task) => !task.archived_at && isConciergeTaskActive(task)).length;
}

export function OpenTaskQueueLink({
  count: providedCount,
  loading: providedLoading,
}: {
  /** Pre-computed active task count from the parent dashboard (avoids duplicate fetch). */
  count?: number | null;
  loading?: boolean;
} = {}) {
  const { user } = useAuth();
  const { lang } = useLang();
  const { staffGo } = useStaffNavigate();
  const usesExternalCount = providedCount !== undefined;
  const [fetchedCount, setFetchedCount] = useState<number | null>(null);
  const [fetchLoading, setFetchLoading] = useState(!usesExternalCount);
  const [fetchFailed, setFetchFailed] = useState(false);
  const userId = user?.id;
  const canUseTaskManager = Boolean(
    userId && TASK_MANAGER_ROLES.includes(user.role as (typeof TASK_MANAGER_ROLES)[number]),
  );

  const refresh = useCallback(() => {
    if (usesExternalCount || !userId || !canUseTaskManager) {
      setFetchLoading(false);
      return;
    }
    setFetchLoading(true);
    setFetchFailed(false);
    void apiFetch<ConciergeTask[]>(
      `/concierge-operational-items?assigned_to=${encodeURIComponent(userId)}`,
      { forceFresh: true },
    )
      .then((tasks) => {
        setFetchedCount(openAssignedTaskCount(tasks));
        setFetchFailed(false);
      })
      .catch(() => {
        setFetchedCount(null);
        setFetchFailed(true);
      })
      .finally(() => {
        setFetchLoading(false);
      });
  }, [canUseTaskManager, userId, usesExternalCount]);

  useEffect(refresh, [refresh]);
  useDebouncedRealtimeSubscription(TASK_EVENTS, refresh, 250);

  if (!canUseTaskManager) return null;

  const isLoading = usesExternalCount ? Boolean(providedLoading) : fetchLoading;
  const displayCount = usesExternalCount
    ? (providedCount ?? "—")
    : fetchFailed || fetchedCount === null
      ? "—"
      : fetchedCount;

  const label = lang === "de" ? "Offene Aufgaben" : "Открытых задач";
  return (
    <Button
      type="button"
      variant="outline"
      className="h-9 rounded-lg bg-card"
      onClick={() => staffGo("/task-manager")}
    >
      <ListChecks className="size-4 text-[var(--brand)]" />
      {label}
      <Badge variant="secondary" className="min-w-6 justify-center rounded-full px-1.5">
        {isLoading ? <LoaderCircle className="size-3 animate-spin" /> : displayCount}
      </Badge>
    </Button>
  );
}
