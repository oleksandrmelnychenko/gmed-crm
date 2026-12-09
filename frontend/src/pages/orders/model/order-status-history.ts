import type { LifecycleEvent, OrderStatusChange } from "./types";

/**
 * The change that put the order into its current status: the pause with its
 * reason, the completion, the cancellation (QA T2-33, pause reason of
 * QA T2-34). An active order shows none.
 */
export function currentStatusChange(
  status: string,
  history: readonly OrderStatusChange[] | null | undefined,
): OrderStatusChange | null {
  if (status === "active") return null;
  return history?.find((change) => change.status === status) ?? null;
}

export type OrderHistoryEntry =
  | { kind: "phase"; at: string; event: LifecycleEvent }
  | { kind: "status"; at: string; change: OrderStatusChange };

/** Phase changes and status changes in one list, newest first. */
export function mergedOrderHistory(
  phases: readonly LifecycleEvent[] | null | undefined,
  statuses: readonly OrderStatusChange[] | null | undefined,
): OrderHistoryEntry[] {
  const entries: OrderHistoryEntry[] = [
    ...(phases ?? []).map((event) => ({ kind: "phase" as const, at: event.created_at, event })),
    ...(statuses ?? []).map((change) => ({ kind: "status" as const, at: change.created_at, change })),
  ];
  const time = (value: string) => {
    const parsed = Date.parse(value);
    return Number.isFinite(parsed) ? parsed : 0;
  };
  return entries.sort((left, right) => time(right.at) - time(left.at));
}
