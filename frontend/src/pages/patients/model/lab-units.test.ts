import { describe, expect, it } from "vitest";

import { labUnitKey } from "./lab-categories";
import { inChosenUnit, incompatibleLabUnits, labConversion, labUnitChoices } from "./lab-units";

const at = (name: string, value: number, from: string, to: string) => labConversion(name, from, to)?.(value);

describe("lab units", () => {
  it("reads a misread litre as a litre", () => {
    expect(labUnitKey("U/I")).toBe(labUnitKey("U/l"));
    expect(labUnitKey("Ед/л")).toBe(labUnitKey("U/L"));
    expect(labUnitKey("Tsnd/µl")).toBe(labUnitKey("10^9/L"));
    expect(labUnitKey("U/ml")).not.toBe(labUnitKey("U/l"));
  });

  it("calculates by the usual factors", () => {
    expect(at("Glukose", 100, "mg/dl", "mmol/l")).toBeCloseTo(5.55, 2);
    expect(at("Glukose (nüchtern)", 5.55, "mmol/l", "mg/dl")).toBeCloseTo(100, 0);
    expect(at("Gesamtcholesterin", 200, "mg/dl", "mmol/l")).toBeCloseTo(5.17, 2);
    expect(at("Triglyceride", 150, "mg/dl", "mmol/l")).toBeCloseTo(1.69, 2);
    expect(at("Kreatinin", 1, "mg/dl", "µmol/l")).toBeCloseTo(88.4, 1);
    expect(at("Harnsäure", 6, "mg/dl", "µmol/l")).toBeCloseTo(356.9, 1);
    expect(at("Vitamin D (25-OH)", 30, "ng/ml", "nmol/l")).toBeCloseTo(74.9, 1);
    expect(at("Freies T4", 1, "ng/dl", "pmol/l")).toBeCloseTo(12.87, 2);
    expect(at("Hämoglobin", 14.5, "g/dl", "g/l")).toBeCloseTo(145, 5);
    expect(at("HbA1c", 48, "mmol/mol Hb", "%")).toBeCloseTo(6.5, 1);
    expect(at("HbA1c", 6.5, "%", "mmol/mol")).toBeCloseTo(47.5, 1);
  });

  it("refuses what is another measurement", () => {
    expect(labConversion("MCHC", "g/dl", "pg")).toBeNull();
    expect(labConversion("Albumin", "%", "g/l")).toBeNull();
    // No molar mass is known: nothing is made up.
    expect(labConversion("Prolaktin", "ng/ml", "nmol/l")).toBeNull();
    expect(incompatibleLabUnits("MCHC", ["g/dl", "pg/Ery"])).toEqual(["g/dl", "pg/Ery"]);
    expect(incompatibleLabUnits("Glukose", ["mg/dl", "mmol/l"])).toEqual([]);
  });

  it("offers the units in use and the usual other one", () => {
    expect(labUnitChoices("Glukose", ["mg/dl"])).toEqual(["mg/dl", "mmol/l", "g/l"]);
    expect(labUnitChoices("Kreatinin", ["mg/dl"])).toContain("µmol/l");
    expect(labUnitChoices("Kreatinin", ["mg/dl"])).not.toContain("mmol/l");
    expect(labUnitChoices("Hämatokrit", ["L/L"])).toEqual(["L/L", "%"]);
    expect(labUnitChoices("Hämatokrit", ["%"])).toEqual(["%", "L/L"]);
    expect(labUnitChoices("Lymphozyten", ["%"])).toEqual(["%"]);
    expect(labUnitChoices("HbA1c", ["%"])).toEqual(["%", "mmol/mol"]);
    expect(labUnitChoices("TSH", ["mIU/L"])).toEqual(["mIU/L"]);
  });

  it("shows the chosen unit and remembers what was printed", () => {
    const result = { analyte_name: "Glukose", result_text: "6,4", numeric_result: 6.4, comparator: null, unit: "ммоль/л", reference_text: "3,9–6,1", reference_low: 3.9, reference_high: 6.1 };
    expect(inChosenUnit(result, new Map([["glukose", "mg/dl"]]))).toMatchObject({
      result_text: "115", unit: "mg/dl", reference_text: "70.3-110", printed: "6,4 ммоль/л (3,9–6,1)",
    });
    expect(inChosenUnit(result, new Map())).toBe(result);
    expect(inChosenUnit({ ...result, result_text: "negativ", numeric_result: null }, new Map([["glukose", "mg/dl"]])).unit).toBe("ммоль/л");
  });
});
