import { describe, expect, it } from "vitest";

import type { ConciergeTask } from "./model";
import {
  shiftReportMonth,
  workReportByConcierge,
  workReportByPatient,
  workReportConcierges,
  workReportCsvText,
  workReportDate,
  workReportRows,
  workReportTotals,
} from "./work-report-model";

function task(patch: Partial<ConciergeTask>): ConciergeTask {
  return {
    id: "t",
    title: "Task",
    kind: "task",
    status: "completed",
    assigned_to: "c1",
    assigned_to_name: "Anna",
    assigned_to_role: "concierge",
    assigned_by: "boss",
    assigned_by_name: "Boss",
    assigned_by_role: "ceo",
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

  it("counts undated work on the day it was first recorded, whatever was edited later", () => {
    const undated = { completed_at: null, work_logged_on: "2026-11-30", updated_at: "2026-12-09T09:00:00Z" };
    expect(workReportDate(task(undated))).toBe("2026-11-30");
    expect(workReportDate(task({ ...undated, due_at: "2026-12-05T09:00:00Z" }))).toBe("2026-12-05");
  });

  it("leaves recorded work with the one who recorded it after a reassignment", () => {
    const moved = [task({ assigned_to: "c2", assigned_to_name: "Boris", work_logged_by: "c1", work_logged_by_name: "Anna" })];
    expect(workReportRows(moved, { month: "2026-12", conciergeId: "c2" })).toEqual([]);
    expect(workReportRows(moved, { month: "2026-12", conciergeId: "c1" })).toHaveLength(1);
    expect(workReportConcierges(moved)).toEqual([{ id: "c1", name: "Anna" }]);
  });

  it("keeps only recorded work of the month and of concierges", () => {
    const rows = workReportRows([
      task({ id: "a", completed_at: "2026-11-30T23:30:00Z", spent_minutes: 90, mileage_km: 12 }),
      task({ id: "b", completed_at: "2026-11-30T12:00:00Z" }),
      task({ id: "c", spent_minutes: null, mileage_km: null }),
      task({ id: "d", assigned_to: "boss", assigned_to_role: "ceo" }),
      task({ id: "e", assigned_to: "manager", assigned_to_role: "patient_manager", assigned_by: "c2", assigned_by_name: "Boris", assigned_by_role: "concierge", spent_minutes: 0, mileage_km: 40 }),
    ], { month: "2026-12" });
    expect(rows.map((row) => [row.taskId, row.conciergeId])).toEqual([["a", "c1"], ["e", "c2"]]);
    expect(workReportTotals(rows)).toEqual({ tasks: 2, minutes: 90, km: 52 });
    // A task one concierge gave to another is the work of the one who does it.
    const shared = [task({ id: "a" }), task({ id: "e", assigned_to: "c2", assigned_to_name: "Boris", assigned_by: "c1", assigned_by_name: "Anna", assigned_by_role: "concierge" })];
    expect(workReportRows(shared, { month: "2026-12", conciergeId: "c2" }).map((row) => row.taskId)).toEqual(["e"]);
    expect(workReportRows(shared, { month: "2026-12", conciergeId: "c1" }).map((row) => row.taskId)).toEqual(["a"]);
    expect(workReportConcierges(shared)).toEqual([{ id: "c1", name: "Anna" }, { id: "c2", name: "Boris" }]);
  });

  it("sums by concierge and by patient", () => {
    const rows = workReportRows([
      task({ id: "a", patient_id: "p1", patient_name: "Pat One", spent_minutes: 30 }),
      task({ id: "b", patient_id: "p1", patient_name: "Pat One", spent_minutes: 45, mileage_km: 10 }),
      task({ id: "c", assigned_to: "c2", assigned_to_name: "Boris", spent_minutes: 20 }),
      task({ id: "h", patient_id: "p9", patient_name: null, spent_minutes: 5 }),
    ], { month: "2026-12" });
    expect(workReportByConcierge(rows)).toEqual([
      { key: "c1", name: "Anna", tasks: 3, minutes: 80, km: 10 },
      { key: "c2", name: "Boris", tasks: 1, minutes: 20, km: 0 },
    ]);
    expect(workReportByPatient(rows)).toEqual([
      { key: "p1", name: "Pat One", tasks: 2, minutes: 75, km: 10 },
      { key: "", name: null, tasks: 1, minutes: 20, km: 0 },
      // a patient whose name the viewer may not read stays a patient
      { key: "p9", name: null, tasks: 1, minutes: 5, km: 0 },
    ]);
  });

  it("moves between months and writes safe spreadsheet cells", () => {
    expect(shiftReportMonth("2026-12", 1)).toBe("2027-01");
    expect(shiftReportMonth("2027-01", -1)).toBe("2026-12");
    expect(workReportCsvText("=SUM(A1)")).toBe("'=SUM(A1)");
    expect(workReportCsvText("Купил лекарство")).toBe("Купил лекарство");
  });
});

describe("work report period", () => {
  it("names the bounds of a month and recognises a whole month", async () => {
    const { reportMonthBounds, reportPeriodMonth } = await import("./work-report-model");
    expect(reportMonthBounds("2026-02")).toEqual({ from: "2026-02-01", to: "2026-02-28" });
    expect(reportMonthBounds("2028-02")).toEqual({ from: "2028-02-01", to: "2028-02-29" });
    expect(reportMonthBounds("2026-12")).toEqual({ from: "2026-12-01", to: "2026-12-31" });
    expect(reportPeriodMonth("2026-12-01", "2026-12-31")).toBe("2026-12");
    expect(reportPeriodMonth("2026-12-01", "2026-12-15")).toBeNull();
    expect(reportPeriodMonth("2026-11-15", "2026-12-14")).toBeNull();
  });
});
