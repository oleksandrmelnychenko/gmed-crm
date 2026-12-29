import { appDateKeyOf } from "@/lib/app-time-zone";

import type { PatientLabResult } from "../../../model/detail-resource-types";
import { inChosenUnit, type LabUnits, type ShownLabResult } from "../../../model/lab-units";
import { labCategoryOf, labLooseKey, labUnitKey, type LabCategoryDecisions } from "../../../model/lab-categories";

/** A result as the table shows it: in the unit the office chose. */
export type LabShownResult = ShownLabResult<PatientLabResult>;

export interface LabCell {
  /** What was measured on that day, latest first; equal values are named once. */
  results: LabShownResult[];
}

export interface LabChange {
  from: PatientLabResult;
  to: PatientLabResult;
  difference: number;
  /** Decimal places the values themselves carry. */
  digits: number;
  percent: number | null;
}

export interface LabMatrixRow {
  key: string;
  name: string;
  latest: PatientLabResult;
  /** Every stored result, latest first. */
  results: PatientLabResult[];
  cells: Map<string, LabCell>;
  change: LabChange | null;
  /** Measured for the first time on the newest day, while others were before. */
  isNew: boolean;
}

export interface LabMatrixPanel {
  key: string;
  /** `null`: neither known nor named by the document. */
  name: string | null;
  rank: number;
  rows: LabMatrixRow[];
  abnormal: number;
}

export interface LabMatrix {
  /** Days of measurement, oldest first. */
  dates: string[];
  panels: LabMatrixPanel[];
  rowCount: number;
}

export function isAbnormal(result: PatientLabResult) {
  return result.abnormal_flag === "low" || result.abnormal_flag === "high" || result.abnormal_flag === "abnormal";
}

const keyOf = (text: string) => text.trim().replace(/\s+/g, " ").toLocaleLowerCase();
const unitOf = (result: PatientLabResult) => labUnitKey(result.unit);

/** A plain number; "< 0,5" is none, a difference to it would be made up. */
function numberOf(result: PatientLabResult): number | null {
  if (result.comparator && result.comparator !== "=") return null;
  const value = result.numeric_result;
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

const sameValue = (a: PatientLabResult, b: PatientLabResult) =>
  keyOf(a.result_text).replace(",", ".") === keyOf(b.result_text).replace(",", ".");

const digitsOf = (value: number) => Math.min(4, String(value).split(".")[1]?.length ?? 0);

function changeOf(results: readonly PatientLabResult[], dateOf: (result: PatientLabResult) => string): LabChange | null {
  const [to] = results;
  const from = results.find((result) => dateOf(result) !== dateOf(to));
  if (!from || unitOf(from) !== unitOf(to)) return null;
  const [before, after] = [numberOf(from), numberOf(to)];
  if (before === null || after === null) return null;
  const digits = Math.max(digitsOf(before), digitsOf(after));
  const difference = Number((after - before).toFixed(digits));
  return { from, to, difference, digits, percent: before === 0 ? null : (difference / Math.abs(before)) * 100 };
}

/**
 * Another unit is another measurement and gets a row of its own. A value stored
 * without a unit joins the row there is, as long as only one is possible and the
 * number fits: 114 without a unit is no 114 mmol/l beside 3,29.
 */
function splitByUnit(results: PatientLabResult[]): PatientLabResult[][] {
  const units = new Map<string, PatientLabResult[]>();
  for (const result of results) {
    const known = units.get(unitOf(result));
    if (known) known.push(result);
    else units.set(unitOf(result), [result]);
  }
  const unnamed = units.get("");
  if (units.size !== 2 || !unnamed) return [...units.values()];
  const [named] = [...units].filter(([unit]) => unit !== "").map(([, own]) => own);
  const numbers = named.map((result) => result.numeric_result).filter((value): value is number => typeof value === "number");
  const [low, high] = [Math.min(...numbers) / 2, Math.max(...numbers) * 2];
  const fits = (result: PatientLabResult) =>
    typeof result.numeric_result !== "number" || (result.numeric_result >= low && result.numeric_result <= high);
  const apart = unnamed.filter((result) => !fits(result));
  return apart.length > 0 ? [[...named, ...unnamed.filter(fits)], apart] : [results];
}

/** Analytes down, days of measurement across. */
export function buildLabMatrix(
  stored: readonly PatientLabResult[],
  lang: "ru" | "de" = "de",
  decisions?: LabCategoryDecisions,
  units: LabUnits = new Map(),
): LabMatrix {
  // The row keeps the stored results: only they are edited.
  const storedById = new Map(stored.map((result) => [result.id, result]));
  const results = stored.map((result) => inChosenUnit(result, units));
  const days = new Map<string, string>();
  const dateOf = (result: PatientLabResult) => {
    let day = days.get(result.id);
    if (day === undefined) {
      day = appDateKeyOf(result.measured_at) || result.measured_at.slice(0, 10);
      days.set(result.id, day);
    }
    return day;
  };
  const dates = [...new Set(results.map(dateOf))].sort();
  const newest = dates.at(-1);
  const analytes = new Map<string, PatientLabResult[]>();
  for (const result of results) {
    const key = labLooseKey(result.analyte_name) || keyOf(result.analyte_name);
    const known = analytes.get(key);
    if (known) known.push(result);
    else analytes.set(key, [result]);
  }

  const panels = new Map<string, LabMatrixPanel>();
  const rows = [...analytes].flatMap(([key, own]) => splitByUnit(own).map((part) => [`${key}|${part.map(unitOf).find(Boolean) ?? ""}`, part] as const));
  for (const [key, own] of rows) {
    // The day counts before the clock: a sheet may name the day alone.
    own.sort((a, b) => dateOf(b).localeCompare(dateOf(a))
      || Date.parse(b.measured_at) - Date.parse(a.measured_at)
      || Date.parse(b.created_at) - Date.parse(a.created_at));
    const cells = new Map<string, LabCell>();
    for (const result of own) {
      const day = dateOf(result);
      const cell = cells.get(day);
      if (!cell) cells.set(day, { results: [result] });
      // A later document often repeats the values of an earlier one.
      else if (!cell.results.some((other) => sameValue(other, result) && unitOf(other) === unitOf(result))) {
        cell.results.push(result);
      }
    }
    // Sheets name different headings or none; one that says something decides.
    const categories = own.map((result) => labCategoryOf(result, lang, decisions));
    const category = categories.reduce((best, next) => (next.rank < best.rank ? next : best));
    const panelKey = category.key;
    let panel = panels.get(panelKey);
    if (!panel) {
      panel = { key: panelKey, name: category.label, rank: category.rank, rows: [], abnormal: 0 };
      panels.set(panelKey, panel);
    }
    const [latest] = own;
    panel.rows.push({
      key,
      name: latest.analyte_name.trim(),
      latest,
      results: own.map((result) => storedById.get(result.id) ?? result),
      cells,
      change: changeOf(own, dateOf),
      isNew: dates.length > 1 && cells.size === 1 && dateOf(latest) === newest,
    });
    if (isAbnormal(latest)) panel.abnormal += 1;
  }

  const sorted = [...panels.values()].sort((a, b) => a.rank - b.rank || (a.name ?? "").localeCompare(b.name ?? ""));
  for (const panel of sorted) panel.rows.sort((a, b) => a.name.localeCompare(b.name));
  return { dates, panels: sorted, rowCount: rows.length };
}
