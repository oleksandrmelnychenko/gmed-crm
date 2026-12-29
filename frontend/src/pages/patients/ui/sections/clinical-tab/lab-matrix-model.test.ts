import { describe, expect, it } from "vitest";

import type { PatientLabResult } from "../../../model/detail-resource-types";
import { buildLabMatrix } from "./lab-matrix-model";

let next = 0;
function result(name: string, day: string, value: number | string, more: Partial<PatientLabResult> = {}): PatientLabResult {
  next += 1;
  return {
    id: `r${next}`, analyte_name: name, measured_at: `${day}T10:00:00Z`, created_at: `${day}T12:00:00Z`,
    result_text: String(value).replace(".", ","), numeric_result: typeof value === "number" ? value : null,
    unit: "mg/dl", abnormal_flag: "normal", panel: "Klinische Chemie", ...more,
  };
}

const rowOf = (results: PatientLabResult[], name: string) =>
  buildLabMatrix(results).panels.flatMap((panel) => panel.rows).find((row) => row.name === name)!;

describe("lab matrix", () => {
  it("puts a later examination beside the earlier one and marks what is new in it", () => {
    const results = [
      result("Eisen", "2026-06-17", 64), result("Kreatinin", "2026-06-17", 0.9),
      result("Eisen", "2026-06-23", 80, { abnormal_flag: "high" }), result("CRP", "2026-06-23", 5),
    ];
    const matrix = buildLabMatrix(results);
    expect(matrix.dates).toEqual(["2026-06-17", "2026-06-23"]);
    expect(matrix.rowCount).toBe(3);
    expect(matrix.panels.reduce((sum, panel) => sum + panel.abnormal, 0)).toBe(1);
    const iron = rowOf(results, "Eisen");
    expect(iron.change).toMatchObject({ difference: 16, percent: 25 });
    expect(iron.isNew).toBe(false);
    expect(rowOf(results, "CRP")).toMatchObject({ isNew: true, change: null });
    expect(rowOf(results, "Kreatinin").cells.has("2026-06-23")).toBe(false);
  });

  it("keeps a value without a unit out of a row whose unit it cannot have", () => {
    const rows = (values: PatientLabResult[]) => buildLabMatrix(values).panels.flatMap((panel) => panel.rows)
      .map((row) => row.results.map((item) => item.numeric_result));
    const inMoles = [
      result("Non-HDL-Cholesterin", "2023-12-11", 3.29, { unit: "mmol/L" }),
      result("Non-HDL-Cholesterin", "2025-12-22", 2.88, { unit: "mmol/L" }),
    ];
    const bare = (value: number) => result("Non-HDL-Cholesterin", "2024-07-22", value, { unit: null });
    expect(rows([...inMoles, bare(114)])).toEqual([[2.88, 3.29], [114]]);
    expect(rows([...inMoles, bare(3.1)])).toEqual([[2.88, 3.1, 3.29]]);
  });

  it("names a value repeated by a later document once and keeps a different one", () => {
    const results = [
      result("Eisen", "2026-06-17", 64), result("eisen ", "2026-06-17", 64), result("Eisen", "2026-06-17", 66),
    ];
    const iron = buildLabMatrix(results).panels[0].rows[0];
    expect(iron.cells.get("2026-06-17")!.results.map((r) => r.numeric_result).sort()).toEqual([64, 66]);
    expect(iron.results).toHaveLength(3);
    expect(iron.change).toBeNull();
  });

  it("makes up no difference to a limit", () => {
    expect(rowOf([result("D-Dimer", "2026-06-17", 100, { comparator: "<" }), result("D-Dimer", "2026-06-23", 120)], "D-Dimer").change).toBeNull();
    expect(rowOf([result("X", "2026-06-17", 0), result("X", "2026-06-23", 0.3)], "X").change).toMatchObject({ difference: 0.3, percent: null });
  });

  it("keeps the decimals of the values", () => {
    expect(rowOf([result("TSH", "2026-06-17", 1.14), result("TSH", "2026-06-23", 1.2)], "TSH").change).toMatchObject({ difference: 0.06, digits: 2 });
  });

  it("keeps a share and an amount of the same name apart", () => {
    const results = ["2026-06-17", "2026-06-23"].flatMap((day) => [
      result("Lymphozyten", day, 37, { unit: "%" }), result("Lymphozyten", day, 2.1, { unit: "Tsd./µl" }),
    ]);
    const matrix = buildLabMatrix(results);
    expect(matrix.rowCount).toBe(2);
    const rows = matrix.panels.flatMap((panel) => panel.rows);
    expect(matrix.panels.map((panel) => panel.key)).toEqual(["diffRelative", "diffAbsolute"]);
    expect(new Set(rows.map((row) => row.key)).size).toBe(2);
    expect(rows.every((row) => row.cells.get("2026-06-17")!.results.length === 1)).toBe(true);
  });

  it("gives every unit a row of its own, also when the days differ", () => {
    const count = (...units: (string | null)[]) => buildLabMatrix(units.map((unit, index) => result("DHEA", `2026-06-1${index + 1}`, 5, { unit }))).rowCount;
    expect(count("\u00b5g/dl", "\u00b5mol/l")).toBe(2);
    expect(count("\u00b5g/dl", "\u03bcg / dL")).toBe(1);
    expect(count("\u00b5g/L", "ug/l")).toBe(1);
    expect(count("mg/dl", null)).toBe(1);
    expect(count("mg/dl", null, "mmol/l")).toBe(3);
  });

  it("gathers one analyte from different headings and keeps the order of the cabinet", () => {
    const matrix = buildLabMatrix([
      result("AP (Alkalische Phosphatase)", "2026-06-17", 70, { panel: "Enzyme" }),
      result("AP (Alkalische Phosphatase)", "2026-06-23", 72, { panel: "Leberwerte" }),
      result("AP (Alkalische Phosphatase)", "2026-07-01", 71, { panel: null }),
      result("Hämoglobin", "2026-06-17", 14, { panel: null }), result("Unklar", "2026-06-17", 1, { panel: "Labor" }),
    ]);
    expect(matrix.panels.map((panel) => [panel.name, panel.rows.length])).toEqual([["Blutbild", 1], ["Leberwerte", 1], [null, 1]]);
  });
});
