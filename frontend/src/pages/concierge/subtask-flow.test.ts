import { describe, expect, it } from "vitest";

import { needsOpenChecklistConfirmation, parentCompletionPath, subtaskTickPath } from "./subtask-flow";

describe("parentCompletionPath", () => {
  const parent = { assigned_to: "assignee", assigned_by: "creator", assigned_by_role: "patient_manager" };

  it("completes a started parent directly and starts an open one first", () => {
    expect(parentCompletionPath({ ...parent, status: "in_progress" }, "creator", "patient_manager")).toEqual(["completed"]);
    expect(parentCompletionPath({ ...parent, status: "open" }, "creator", "patient_manager")).toEqual(["in_progress", "completed"]);
  });

  it("does not offer completion to an assignee who cannot complete the parent", () => {
    expect(parentCompletionPath({ ...parent, status: "in_progress" }, "assignee", "concierge")).toBeNull();
  });
});

describe("subtaskTickPath", () => {
  const task = { assigned_to: "me", assigned_by: "me", assigned_by_role: "concierge" };
  it("completes an own subtask in one tick and takes it back with the next", () => {
    expect(subtaskTickPath({ ...task, status: "open" }, "me", "concierge")).toEqual(["in_progress", "completed"]);
    expect(subtaskTickPath({ ...task, status: "completed" }, "me", "concierge")).toEqual(["in_progress"]);
  });

  it("hands a subtask of somebody else over for review", () => {
    const given = { ...task, assigned_by: "pm", assigned_by_role: "patient_manager" };
    expect(subtaskTickPath({ ...given, status: "open" }, "me", "concierge")).toEqual(["in_progress", "review"]);
    expect(subtaskTickPath({ ...given, status: "completed" }, "me", "concierge")).toBeNull();
    expect(subtaskTickPath({ ...given, assigned_to: "colleague", status: "open" }, "me", "concierge")).toBeNull();
  });
});

describe("needsOpenChecklistConfirmation (concierge QA A F8 / B S3-3)", () => {
  it("asks only when a task with unticked steps is completed", () => {
    const task = { status: "in_progress" as const, checklist_total: 2, checklist_completed: 1 };
    expect(needsOpenChecklistConfirmation(task, "completed")).toBe(true);
    expect(needsOpenChecklistConfirmation(task, "review")).toBe(false);
    expect(needsOpenChecklistConfirmation({ ...task, checklist_completed: 2 }, "completed")).toBe(false);
    expect(needsOpenChecklistConfirmation({ ...task, checklist_total: 0, checklist_completed: 0 }, "completed")).toBe(false);
  });
});
