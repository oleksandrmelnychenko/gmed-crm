import { isPassiveRealtimeBatch, passiveRefreshDue } from "@/pages/concierge/use-task-realtime";
import type { RealtimeEvent } from "@/lib/realtime";

export function skipPassiveOrderRefresh(
  events: readonly RealtimeEvent[],
  workspaceLoadedAt: number,
  now = Date.now(),
): boolean {
  return isPassiveRealtimeBatch(events) && !passiveRefreshDue(workspaceLoadedAt, now);
}
