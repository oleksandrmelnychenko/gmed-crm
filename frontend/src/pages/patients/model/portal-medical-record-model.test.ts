import { describe, expect, it } from "vitest";

import {
  buildPortalDiagnosisTree,
  withPortalVitalRowKeys,
  type PortalDiagnosisTreeItem,
} from "./portal-medical-record-model";

describe("buildPortalDiagnosisTree", () => {
  it("orders main diagnoses before secondary ones and nests sub-diagnoses under their parent", () => {
    const entered: Array<PortalDiagnosisTreeItem & { label: string }> = [
      { id: "sec-1", parent_id: null, kind: "secondary", label: "Secondary root" },
      { id: "child-b", parent_id: "main-1", kind: "secondary", label: "Secondary child" },
      { id: "grandchild-1", parent_id: "child-a", kind: "secondary", label: "Grandchild" },
      { id: "main-1", parent_id: null, kind: "main", label: "Main root" },
      { id: "child-a", parent_id: "main-1", kind: "main", label: "Main child" },
      { id: "orphan-1", parent_id: "missing-parent", kind: "secondary", label: "Orphan treated as root" },
    ];

    const ordered = buildPortalDiagnosisTree(entered);
    expect(ordered.map((item) => item.id)).toEqual([
      "main-1",
      "child-a",
      "grandchild-1",
      "child-b",
      "sec-1",
      "orphan-1",
    ]);
  });

  it("avoids infinite recursion on cyclic or self-parenting records", () => {
    const entered: PortalDiagnosisTreeItem[] = [
      { id: "root", parent_id: null, kind: "main" },
      { id: "self", parent_id: "self", kind: "secondary" },
      { id: "cycle-a", parent_id: "cycle-b", kind: "secondary" },
      { id: "cycle-b", parent_id: "cycle-a", kind: "secondary" },
    ];

    const ordered = buildPortalDiagnosisTree(entered);
    expect(ordered.map((item) => item.id)).toEqual(["root"]);
  });

  it("handles large diagnosis trees in linear time", () => {
    const entered: PortalDiagnosisTreeItem[] = [];
    for (let i = 0; i < 1500; i += 1) {
      entered.push({
        id: `diag-${i}`,
        parent_id: i % 5 === 0 ? null : `diag-${i - 1}`,
        kind: i % 3 === 0 ? "main" : "secondary",
      });
    }

    const start = performance.now();
    const ordered = buildPortalDiagnosisTree(entered);
    const elapsedMs = performance.now() - start;

    expect(ordered).toHaveLength(1500);
    expect(new Set(ordered.map((item) => item.id)).size).toBe(1500);
    expect(elapsedMs).toBeLessThan(150);
  });
});

describe("withPortalVitalRowKeys", () => {
  it("reverses measurements into newest-first order with deterministic unique domain keys", () => {
    const rows = withPortalVitalRowKeys([
      { measured_at: "2026-11-01T08:00:00Z", bp_systolic: 120, bp_diastolic: 80, heart_rate: 68 },
      { measured_at: "2026-11-02T08:00:00Z", bp_systolic: 125, bp_diastolic: 82, heart_rate: 72 },
      { measured_at: "2026-11-02T08:00:00Z", bp_systolic: 125, bp_diastolic: 82, heart_rate: 72 },
    ]);

    expect(rows.map((row) => row.item.measured_at)).toEqual([
      "2026-11-02T08:00:00Z",
      "2026-11-02T08:00:00Z",
      "2026-11-01T08:00:00Z",
    ]);
    const keys = rows.map((row) => row.rowKey);
    expect(new Set(keys).size).toBe(3);
    expect(keys[0]).toContain("2026-11-02T08:00:00Z");
    expect(keys[1]).toBe(`${keys[0]}#2`);
  });
});
