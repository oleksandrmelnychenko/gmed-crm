import { appDateKeyOf } from "@/lib/app-time-zone";

import type { PatientLabResult } from "../../../model/detail-resource-types";
import { labCategoryOf, type LabCategoryDecisions } from "../../../model/lab-categories";

export interface LabCell {
  /** What was measured on that day, latest first; equal values are named once. */
  results: PatientLabResult[];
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
const unitOf = (result: PatientLabResult) => (result.unit ?? "").replace(/\s+/g, "").replace(/μ/g, "µ").toLowerCase();

/** A plain number; "< 0,5" is none, a difference to it would be made up. */
function numberOf(result: PatientLabResult): number | null {
  if (result.comparator && result.comparator !== "=") return null;
  const value = result.numeric_result;
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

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
 * "Lymphozyten" in % and in Tsd./µl are two measurements: units that occur side by
 * side on one day, and a share beside an amount, get rows of their own.
 */
function splitByUnit(results: PatientLabResult[], dateOf: (result: PatientLabResult) => string): PatientLabResult[][] {
  const units = new Map<string, PatientLabResult[]>();
  for (const result of results) {
    const unit = unitOf(result);
    const known = units.get(unit);
    if (known) known.push(result);
    else units.set(unit, [result]);
  }
  if (units.size < 2) return [results];
  const parts: { units: Set<string>; results: PatientLabResult[] }[] = [];
  for (const [unit, own] of units) {
    const days = new Set(own.map(dateOf));
    const home = parts.find((part) => part.units.has("%") === (unit === "%")
      && !part.results.some((result) => days.has(dateOf(result)) && unit && unitOf(result)));
    if (home) {
      home.units.add(unit);
      home.results.push(...own);
    } else parts.push({ units: new Set([unit]), results: [...own] });
  }
  return parts.map((part) => part.results);
}

/** Analytes down, days of measurement across. */
export function buildLabMatrix(
  results: readonly PatientLabResult[],
  lang: "ru" | "de" = "de",
  decisions?: LabCategoryDecisions,
): LabMatrix {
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
    const key = keyOf(result.analyte_name);
    const known = analytes.get(key);
    if (known) known.push(result);
    else analytes.set(key, [result]);
  }

  const panels = new Map<string, LabMatrixPanel>();
  const rows = [...analytes].flatMap(([key, own]) => splitByUnit(own, dateOf).map((part, index) => [index ? `${key}|${index}` : key, part] as const));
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
      else if (!cell.results.some((other) => keyOf(other.result_text) === keyOf(result.result_text) && unitOf(other) === unitOf(result))) {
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
      results: own,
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
