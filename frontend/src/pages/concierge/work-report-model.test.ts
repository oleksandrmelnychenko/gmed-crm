import { describe, expect, it } from "vitest";

import type { ConciergeTask } from "./model";
import {
  shiftReportMonth,
  workReportByConcierge,
  workReportByPatient,
  workReportCsvText,
  workReportDate,
  workReportHours,
  workReportRows,
  workReportTotals,
} from "./work-report-model";

const concierges = [{ id: "c1", name: "Anna" }, { id: "c2", name: "Boris" }];

function task(patch: Partial<ConciergeTask>): ConciergeTask {
  return {
    id: "t",
    title: "Task",
    kind: "task",
    status: "completed",
    assigned_to: "c1",
    assigned_by: "boss",
    starts_at: null,
    ends_at: null,
    due_at: null,
    completed_at: "2026-12-10T10:00:00Z",
    updated_at: "2026-12-10T10:00:00Z",
    patient_id: null,
    patient_name: null,
    spent_minutes: 60,
    mileage_km: 0,
    ...patch,
  } as ConciergeTask;
}

describe("concierge work report", () => {
  it("counts a task on the Berlin day it was completed", () => {
    // 23:30 UTC on 30 November is already 1 December in Berlin.
    expect(workReportDate(task({ completed_at: "2026-11-30T23:30:00Z" }))).toBe("2026-12-01");
    expect(workReportDate(task({ completed_at: null, due_at: "2026-12-05T09:00:00Z", starts_at: "2026-11-20T09:00:00Z" })))
      .toBe("2026-12-05");
    expect(workReportDate(task({ kind: "event", completed_at: null, starts_at: "2026-12-07T09:00:00Z", ends_at: "2026-12-08T09:00:00Z" })))
      .toBe("2026-12-07");
    expect(workReportDate(task({ completed_at: null, updated_at: "2026-12-09T09:00:00Z" }))).toBe("2026-12-09");
  });

  it("keeps only recorded work of the month and of concierges", () => {
    const rows = workReportRows([
      task({ id: "a", completed_at: "2026-11-30T23:30:00Z", spent_minutes: 90, mileage_km: 12 }),
      task({ id: "b", completed_at: "2026-11-30T12:00:00Z" }),
      task({ id: "c", spent_minutes: null, mileage_km: null }),
      task({ id: "d", assigned_to: "boss", assigned_by: "boss" }),
      task({ id: "e", assigned_to: "manager", assigned_by: "c2", spent_minutes: 0, mileage_km: 40 }),
    ], concierges, { month: "2026-12" });
    expect(rows.map((row) => [row.taskId, row.conciergeId])).toEqual([["a", "c1"], ["e", "c2"]]);
    expect(workReportTotals(rows)).toEqual({ tasks: 2, minutes: 90, km: 52 });
    expect(workReportRows([task({ id: "a" }), task({ id: "e", assigned_to: "c2" })], concierges, { month: "2026-12", conciergeId: "c2" })
      .map((row) => row.taskId)).toEqual(["e"]);
  });

  it("sums by concierge and by patient", () => {
    const rows = workReportRows([
      task({ id: "a", patient_id: "p1", patient_name: "Pat One", spent_minutes: 30 }),
      task({ id: "b", patient_id: "p1", patient_name: "Pat One", spent_minutes: 45, mileage_km: 10 }),
      task({ id: "c", assigned_to: "c2", spent_minutes: 20 }),
    ], concierges, { month: "2026-12" });
    expect(workReportByConcierge(rows)).toEqual([
      { key: "c1", name: "Anna", tasks: 2, minutes: 75, km: 10 },
      { key: "c2", name: "Boris", tasks: 1, minutes: 20, km: 0 },
    ]);
    expect(workReportByPatient(rows)).toEqual([
      { key: "p1", name: "Pat One", tasks: 2, minutes: 75, km: 10 },
      { key: "", name: null, tasks: 1, minutes: 20, km: 0 },
    ]);
  });

  it("moves between months and writes safe spreadsheet cells", () => {
    expect(shiftReportMonth("2026-12", 1)).toBe("2027-01");
    expect(shiftReportMonth("2027-01", -1)).toBe("2026-12");
    expect(workReportHours(90)).toBe("1.50");
    expect(workReportCsvText("=SUM(A1)")).toBe("'=SUM(A1)");
    expect(workReportCsvText("Купил лекарство")).toBe("Купил лекарство");
  });
});
