import type { OrderStatusTransition } from "./types";

type LifecycleTransition = {
  phase: string;
  blocked: boolean;
  reasons: string[];
};

type LifecycleLike = {
  next_stage: string | null;
  allowed_transitions?: LifecycleTransition[] | null;
  allowed_status_transitions?: OrderStatusTransition[] | null;
};

export type OrderNextStep =
  | { kind: "terminal"; status: "cancelled" | "completed" }
  | { kind: "phase"; nextPhase: string; blocked: boolean; reasons: string[] }
  | { kind: "completion"; blocked: boolean; reasons: string[] };

export function orderStatusBlockerReason(status: string) {
  return `Order status must be active (currently ${status})`;
}

export function parseOrderStatusBlocker(reason: string): string | null {
  return reason.match(/^Order status must be active (?:before changing phase )?\(currently ([a-z_]+)\)$/)?.[1] ?? null;
}

export function resolveOrderNextStep(order: {
  status: string;
  lifecycle?: LifecycleLike | null;
}): OrderNextStep {
  if (order.status === "cancelled" || order.status === "completed") {
    return { kind: "terminal", status: order.status };
  }
  const lifecycle = order.lifecycle;
  const phaseTransition = lifecycle?.allowed_transitions?.[0];
  if (lifecycle?.next_stage) {
    return {
      kind: "phase",
      nextPhase: lifecycle.next_stage,
      blocked: Boolean(phaseTransition?.blocked),
      reasons: phaseTransition?.reasons ?? [],
    };
  }
  const completion = lifecycle?.allowed_status_transitions?.find(
    (transition) => transition.status === "completed",
  );
  if (completion) {
    return {
      kind: "completion",
      blocked: completion.blocked,
      reasons: completion.reasons,
    };
  }
  return {
    kind: "completion",
    blocked: true,
    reasons: [orderStatusBlockerReason(order.status)],
  };
}
