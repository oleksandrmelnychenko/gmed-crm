import { describe, expect, it } from "vitest";

import { currentStatusChange, mergedOrderHistory } from "./order-status-history";
import type { LifecycleEvent, OrderStatusChange } from "./types";

const change = (
  status: OrderStatusChange["status"],
  created_at: string,
  note: string | null = null,
): OrderStatusChange => ({
  from_status: status === "active" ? "paused" : "active",
  status,
  note,
  changed_by: "00000000-0000-0000-0000-000000000001",
  changed_by_name: "Synthetic Manager",
  created_at,
});

const phase = (to_stage: string, created_at: string): LifecycleEvent => ({
  from_stage: null,
  to_stage,
  transition_kind: "forward",
  note: null,
  created_at,
});

describe("currentStatusChange", () => {
  const history = [
    change("paused", "2026-12-08T10:00:00Z", "Patient travels later"),
    change("active", "2026-12-07T09:00:00Z"),
    change("paused", "2026-12-06T09:00:00Z", "Older pause"),
  ];

  it("names the latest change into the current status", () => {
    expect(currentStatusChange("paused", history)?.note).toBe("Patient travels later");
    expect(currentStatusChange("completed", [change("completed", "2026-12-09T08:00:00Z")])?.changed_by_name).toBe(
      "Synthetic Manager",
    );
  });

  it("shows nothing for an active order or without a recorded change", () => {
    expect(currentStatusChange("active", history)).toBeNull();
    expect(currentStatusChange("cancelled", history)).toBeNull();
    expect(currentStatusChange("paused", undefined)).toBeNull();
  });
});

describe("mergedOrderHistory", () => {
  it("puts phase and status changes in one list, newest first", () => {
    const merged = mergedOrderHistory(
      [phase("intake", "2026-12-05T10:00:00Z"), phase("discovery", "2026-12-01T10:00:00Z")],
      [change("completed", "2026-12-09T08:00:00Z"), change("paused", "2026-12-06T09:00:00Z")],
    );
    expect(merged.map((entry) => (entry.kind === "phase" ? entry.event.to_stage : entry.change.status))).toEqual([
      "completed",
      "paused",
      "intake",
      "discovery",
    ]);
  });

  it("takes payloads without a status history", () => {
    expect(mergedOrderHistory([phase("discovery", "2026-12-01T10:00:00Z")], undefined)).toHaveLength(1);
    expect(mergedOrderHistory(undefined, undefined)).toEqual([]);
  });
});
