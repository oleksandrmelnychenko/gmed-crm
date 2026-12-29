import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

import { describe, expect, it } from "vitest";

import { labCategoryOf, labLooseKey, labUnitKey } from "./lab-categories";
import { formatLabReference } from "./lab-format";
import { labConversion } from "./lab-units";

/** The server prints results by the same rules; its test reads the same file. */
const FILE = resolve(process.cwd(), "../crates/server/src/routes/patients/lab_presentation_cases.json");

type Cases = {
  categories: [name: string, unit: string, panel: string, key: string | null][];
  units: [unit: string, key: string][];
  conversions: [name: string, value: number, from: string, to: string, result: number | null][];
  references: [text: string, shown: string][];
  names: [name: string, key: string][];
};

const categoryKey = (name: string, unit: string, panel: string) => {
  const { key } = labCategoryOf({ analyte_name: name, unit, panel }, "de");
  return key === "" || key.startsWith("panel:") ? null : key;
};
const converted = (name: string, value: number, from: string, to: string) => {
  const result = labConversion(name, from, to)?.(value);
  return result === undefined ? null : Number(result.toPrecision(3));
};

describe("screen and paper", () => {
  const cases = JSON.parse(readFileSync(FILE, "utf8")) as Cases;
  // `LAB_CASES=write` answers the questions of the file anew after a change of the rules.
  if (process.env.LAB_CASES === "write") {
    writeFileSync(FILE, `${JSON.stringify({
      categories: cases.categories.map(([name, unit, panel]) => [name, unit, panel, categoryKey(name, unit, panel)]),
      units: cases.units.map(([unit]) => [unit, labUnitKey(unit)]),
      conversions: cases.conversions.map(([name, value, from, to]) => [name, value, from, to, converted(name, value, from, to)]),
      references: cases.references.map(([text]) => [text, formatLabReference(text, "de")]),
      names: cases.names.map(([name]) => [name, labLooseKey(name)]),
    }, null, 1)}\n`);
  }

  it("arrange results by the same rules", () => {
    for (const [name, unit, panel, key] of cases.categories) expect(categoryKey(name, unit, panel), `${name} | ${unit} | ${panel}`).toBe(key);
    for (const [unit, key] of cases.units) expect(labUnitKey(unit), unit).toBe(key);
    for (const [name, value, from, to, result] of cases.conversions) expect(converted(name, value, from, to), `${name} ${from} -> ${to}`).toBe(result);
    for (const [text, shown] of cases.references) expect(formatLabReference(text, "de"), text).toBe(shown);
    for (const [name, key] of cases.names) expect(labLooseKey(name), name).toBe(key);
  });
});
