import { describe, expect, it } from "vitest";

import {
  createInitialPatientDetailPageState,
  createPatientDetailPageFieldPatch,
  patientDetailPageReducer,
} from "./detail-page-state";

describe("patientDetailPageReducer", () => {
  it("returns the exact same state reference when a patch introduces no value changes", () => {
    const initial = createInitialPatientDetailPageState(new URLSearchParams("tab=orders"));

    const afterObjectNoOp = patientDetailPageReducer(initial, {
      activeTab: "orders",
      assignBusy: false,
      version: 0,
    });
    expect(afterObjectNoOp).toBe(initial);

    const afterFieldNoOp = patientDetailPageReducer(
      initial,
      createPatientDetailPageFieldPatch("documentStatusFilter", (current) => current),
    );
    expect(afterFieldNoOp).toBe(initial);
  });

  it("produces a new state object when at least one field changes", () => {
    const initial = createInitialPatientDetailPageState(new URLSearchParams());

    const updated = patientDetailPageReducer(
      initial,
      createPatientDetailPageFieldPatch("version", (current) => current + 1),
    );
    expect(updated).not.toBe(initial);
    expect(updated.version).toBe(1);
    expect(updated.tabVersion).toBe(0);
  });
});
