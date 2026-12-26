import { describe, expect, it } from "vitest";

import type { ConciergeTask, ConciergeTaskFilters } from "./model";
import { boardStatuses, earlierCompletedTasks, nextTaskStatus, taskPeople, taskTimeLine, taskPatients } from "./task-board-model";

const now = new Date("2026-12-21T10:00:00Z");
const task = (patch: Partial<ConciergeTask>) => ({
  id: "t", kind: "task", title: "Buy", status: "open", starts_at: null, ends_at: null, due_at: null,
  completed_at: null, archived_at: null, ...patch,
}) as ConciergeTask;
const filters: ConciergeTaskFilters = {
  patient: "all",
  query: "", assignee: "all", status: "all", priority: "all", kind: "all", audience: "all", timing: "all", archive: "active",
};

describe("task board", () => {
  it("offers one next step", () => {
    expect(nextTaskStatus(task({}), ["open", "in_progress", "on_hold"])).toBe("in_progress");
    expect(nextTaskStatus(task({ status: "in_progress" }), ["in_progress", "review", "completed"])).toBe("completed");
    expect(nextTaskStatus(task({ status: "in_progress" }), ["in_progress", "on_hold", "review"])).toBe("review");
    expect(nextTaskStatus(task({}), ["open"])).toBeNull();
    expect(nextTaskStatus(task({ status: "completed" }), ["completed", "in_progress"])).toBeNull();
  });

  it("filters by everybody with a task in the list, archive and former colleagues included", () => {
    expect(taskPeople([
      task({ assigned_to: "gone", assigned_to_name: "Anna", archived_at: "2026-12-01T10:00:00Z" }),
      task({ assigned_to: "c2", assigned_to_name: "Boris" }),
    ], [{ id: "c2", name: "Boris" }, { id: "c3", name: "Clara" }])).toEqual([
      { id: "gone", name: "Anna" }, { id: "c2", name: "Boris" }, { id: "c3", name: "Clara" },
    ]);
  });

  it("says in words when a task is due", () => {
    expect(taskTimeLine(task({ due_at: "2026-12-22T11:00:00Z" }), now, "ru")).toEqual({ text: "до 22.12.2026 12:00", overdue: false });
    expect(taskTimeLine(task({ due_at: "2026-12-20T11:00:00Z" }), now, "de")).toEqual({ text: "Überfällig: 20.12.2026 12:00", overdue: true });
    expect(taskTimeLine(task({ kind: "event", starts_at: "2026-12-22T09:00:00Z", ends_at: "2026-12-22T11:00:00Z" }), now, "ru").text)
      .toBe("22.12.2026 10:00 – 12:00");
    expect(taskTimeLine(task({}), now, "ru").text).toBe("Без срока");
  });

  it("shows only columns with tasks besides the two active ones", () => {
    expect(boardStatuses([task({ status: "on_hold" })], filters, false)).toEqual(["open", "in_progress", "on_hold"]);
    expect(boardStatuses([], filters, true)).toEqual(["open", "in_progress", "completed"]);
    expect(boardStatuses([task({ status: "completed" })], { status: "completed", archive: "active" }, false)).toEqual(["completed"]);
  });

  it("folds only what was completed a week ago or longer", () => {
    const old = task({ id: "old", status: "completed", completed_at: "2026-12-01T10:00:00Z" });
    const fresh = task({ id: "fresh", status: "completed", completed_at: "2026-12-20T10:00:00Z" });
    expect(earlierCompletedTasks([old, fresh], filters, now).map((row) => row.id)).toEqual(["old"]);
    expect(earlierCompletedTasks([old], { ...filters, query: "buy" }, now)).toEqual([]);
  });
});

describe("patients of the listed tasks", () => {
  it("names each once, those with an order under way first", () => {
    const row = (patient_id: string | null, patient_name: string | null, patient_has_active_order = false) => ({ patient_id, patient_name, patient_has_active_order });
    expect(taskPatients([row("a", "Anna"), row("b", "Boris", true), row("a", "Anna"), row(null, null), row("c", null)])).toEqual([
      { id: "b", name: "Boris", activeOrder: true },
      { id: "a", name: "Anna", activeOrder: false },
    ]);
  });
});
