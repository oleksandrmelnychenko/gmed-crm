import { useCallback, useEffect, useRef } from "react";
import { useDebouncedRealtimeSubscription, useRealtimeConnectionStatus, type RealtimeEvent } from "@/lib/realtime";

export const TASK_REALTIME_EVENTS = [
  "realtime.connected", "realtime.resync_required",
  "task.created", "task.status_changed",
  "concierge_operational_item.created", "concierge_operational_item.updated",
  "concierge_operational_item.deleted", "concierge_operational_item.archived",
  "concierge_operational_item.restored", "concierge_operational_item.reminder_sent",
  "concierge_operational_item.comment_added", "concierge_operational_item.comment_edited",
  "concierge_operational_item.comment_deleted", "concierge_operational_item.checklist_item_added",
  "concierge_operational_item.checklist_item_toggled", "concierge_operational_item.checklist_item_edited",
  "concierge_operational_item.checklist_item_deleted", "concierge_operational_item.attachment_added",
  "concierge_operational_item.attachment_deleted",
] as const;

export function taskRealtimeBatchAffects(events: readonly RealtimeEvent[], taskId?: string | null) {
  return events.some(event => event.type.startsWith("realtime.") || !taskId || event.entity_id === taskId);
}

export const PASSIVE_REFRESH_MIN_GAP_MS = 3_000;

export function isPassiveRealtimeBatch(events: readonly RealtimeEvent[]) {
  return events.length > 0 && events.every(event => event.type === "realtime.connected");
}

export function passiveRefreshDue(lastRefreshAt: number, now = Date.now()) {
  return now - lastRefreshAt >= PASSIVE_REFRESH_MIN_GAP_MS;
}

export function useTaskRealtimeRefresh(
  refresh: () => void,
  { enabled = true, busy = false, pollingPaused = false, taskId, eventTypes = TASK_REALTIME_EVENTS }: {
    enabled?: boolean;
    busy?: boolean;
    pollingPaused?: boolean;
    taskId?: string | null;
    eventTypes?: readonly string[];
  } = {},
) {
  const { status } = useRealtimeConnectionStatus();
  const latest = useRef({ refresh, enabled, busy });
  const queued = useRef(false);
  const lastRefresh = useRef(0);
  useEffect(() => { lastRefresh.current = Date.now(); }, []);
  const requestRefresh = useCallback(() => {
    const current = latest.current;
    if (!current.enabled) return;
    if (current.busy || document.visibilityState !== "visible" || !navigator.onLine) {
      queued.current = true;
      return;
    }
    queued.current = false;
    lastRefresh.current = Date.now();
    current.refresh();
  }, []);
  const requestPassiveRefresh = useCallback(() => {
    if (passiveRefreshDue(lastRefresh.current)) requestRefresh();
  }, [requestRefresh]);

  useEffect(() => {
    latest.current = { refresh, enabled, busy };
    if (!enabled) queued.current = false;
    else if (!busy && queued.current) requestRefresh();
  }, [refresh, enabled, busy, requestRefresh]);

  useDebouncedRealtimeSubscription(eventTypes, (_event, events) => {
    if (!taskRealtimeBatchAffects(events, taskId)) return;
    if (isPassiveRealtimeBatch(events)) requestPassiveRefresh();
    else requestRefresh();
  });

  useEffect(() => {
    if (!enabled) return;
    const timer = window.setInterval(() => {
      if (!pollingPaused && Date.now() - lastRefresh.current >= (status === "connected" ? 60_000 : 10_000)) requestRefresh();
    }, 1_000);
    window.addEventListener("focus", requestPassiveRefresh);
    window.addEventListener("online", requestPassiveRefresh);
    document.addEventListener("visibilitychange", requestPassiveRefresh);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", requestPassiveRefresh);
      window.removeEventListener("online", requestPassiveRefresh);
      document.removeEventListener("visibilitychange", requestPassiveRefresh);
    };
  }, [enabled, pollingPaused, status, requestRefresh, requestPassiveRefresh]);
}
