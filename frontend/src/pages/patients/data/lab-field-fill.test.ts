import { describe, expect, it } from "vitest";

import type { ClinicalDocumentImportCandidate } from "./clinical-document-import";
import { fillLabField, labFillTargets } from "./lab-field-fill";

const row = (id: string, normalized: Record<string, unknown>, target = "lab_result") =>
  ({ id, target, normalized, selected: true }) as unknown as ClinicalDocumentImportCandidate;

describe("lab field fill", () => {
  it("gives the date to every lab row without one", () => {
    const rows = [
      row("a", { measured_on: "2023-04-19" }),
      row("b", { measured_on: null }),
      row("c", {}),
      row("d", {}, "diagnosis"),
    ];
    const filled = fillLabField(rows, "a", "measured_on");
    expect(filled.map((item) => item.normalized.measured_on)).toEqual([
      "2023-04-19", "2023-04-19", "2023-04-19", undefined,
    ]);
    expect(labFillTargets(filled, "a", "measured_on").size).toBe(0);
  });

  it("corrects a report of one day at once", () => {
    const rows = [
      row("a", { measured_on: "2023-04-18" }),
      row("b", { measured_on: "2023-04-19" }),
      row("c", { measured_on: "2023-04-19" }),
    ];
    expect([...labFillTargets(rows, "a", "measured_on")]).toEqual(["b", "c"]);
  });

  it("keeps the rows of a sheet with several days", () => {
    const rows = [
      row("a", { measured_on: "2023-04-18" }),
      row("b", { measured_on: "2023-04-19" }),
      row("c", { measured_on: "2024-01-01" }),
      row("d", {}),
    ];
    expect([...labFillTargets(rows, "a", "measured_on")]).toEqual(["d"]);
  });

  it("offers nothing for an empty field", () => {
    expect(labFillTargets([row("a", { laboratory_name: " " }), row("b", {})], "a", "laboratory_name").size).toBe(0);
  });
});
