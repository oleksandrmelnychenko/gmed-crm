import { describe, expect, it } from "vitest";

import { labUnitKey } from "./lab-categories";
import { labAliases, labCanonicalName, labNameIn, proposeLabJoins } from "./lab-names";

describe("names of one laboratory analyte", () => {
  it("calls an analyte by its joined name", () => {
    const aliases = labAliases([{ alias_key: "free t3", alias_name: "Free T3", target_name: "FT3" }]);
    expect(labCanonicalName(" Free  T3", aliases)).toBe("FT3");
    expect(labCanonicalName("FT4", aliases)).toBe("FT4");
  });

  it("proposes the same analyte in other languages and keeps the German name", () => {
    expect(proposeLabJoins(["Free T3", "FT3", "АСТ", "GOT (ASAT)", "Haemoglobin (HGB)", "Hämoglobin", "Гемоглобин", "Monocyte (MON %)", "Monocyte (MON #)", "Monozyten", "Lipase"]))
      .toEqual([
        { target: "Hämoglobin", names: ["Hämoglobin", "Haemoglobin (HGB)", "Гемоглобин"] },
        { target: "Monozyten", names: ["Monozyten", "Monocyte (MON #)", "Monocyte (MON %)"] },
        { target: "GOT (ASAT)", names: ["GOT (ASAT)", "АСТ"] },
        { target: "FT3", names: ["FT3", "Free T3"] },
      ]);
  });

  it("leaves apart what is measured differently", () => {
    for (const pair of [["Zink (Zn, AAS)", "Zink i.B. (Zn, AAS)"], ["Vitamin B12", "Active Vitamin B12"], ["CRP", "CRP hs"], ["Calcium", "Corrected Calcium"],
      ["Magnesium", "Magnesium intraerythrozytär"], ["Testosterone", "Free Testosterone % Calculation"], ["Глюкоза", "Моча: глюкоза"], ["HDL", "Non HDL Cholesterol Calculation"],
      ["Red Cell Distribution Width (RDW-CV)", "Red Cell Distribution Width SD (RDW-SD)"], ["Glucose", "Glukose (nüchtern)"]]) {
      expect(proposeLabJoins(pair), pair.join(" / ")).toEqual([]);
    }
    expect(proposeLabJoins(["TSH", "tsh "])).toEqual([]);
  });

  it("knows one unit in either alphabet, but converts none", () => {
    for (const [a, b] of [["мкмоль/л", "µmol/l"], ["ммоль/л", "mmol/L"], ["Ед/л", "U/l"], ["×10⁹/л", "10^9/L"], ["Tsd/µl", "Tsd./μl"], ["uUI/ml", "μIU/mL"], ["г/л", "g/l"], ["мм/ч", "mm/h"], ["ml/min/1,73m²", "mL/min/1.73m2"]]) {
      expect(labUnitKey(a), a).toBe(labUnitKey(b));
    }
    // The same size under another name.
    for (const [a, b] of [["Tsd./µl", "10^9/L"], ["×10⁹/л", "Tsd/µl"], ["Mio./μl", "10^12/L"], ["×10¹²/л", "Mio/µl"], ["ng/mL", "ug/L"], ["pg/Ery", "pg"], ["pg/ml", "ng/l"], ["uUI/ml", "mU/l"], ["mmol/mol Hb", "mmol/mol"], ["10*3/uL", "10^9/L"]]) {
      expect(labUnitKey(a), a).toBe(labUnitKey(b));
    }
    for (const [a, b] of [["L/L", "%"], ["ng/ml", "ng/dl"], ["µg/l", "µg/dl"], ["mg/l", "mg/l FEU"], ["U/l", "mU/l"], ["10^9/L", "10^12/L"]]) expect(labUnitKey(a), a).not.toBe(labUnitKey(b));
    for (const [a, b] of [["mg/dl", "mmol/l"], ["g/dl", "g/l"], ["pg/ml", "pmol/l"], ["%", "Tsd./µl"]]) expect(labUnitKey(a)).not.toBe(labUnitKey(b));
  });

  it("names a known analyte in the language of the cabinet", () => {
    const all = (name: string) => (["de", "en", "es", "ru"] as const).map((lang) => labNameIn(name, lang));
    expect(all("Haemoglobin (HGB)")).toEqual(["Hämoglobin", "Hemoglobin", "Hemoglobina", "Гемоглобин"]);
    expect(all("ГГТ")).toEqual(["Gamma-GT", "Gamma-GT", "Gamma-GT", "ГГТ"]);
    expect(all("FT3")).toEqual(["Freies T3", "Free T3", "T3 libre", "Свободный T3"]);
    for (const other of ["Zink i.B. (Zn, AAS)", "CRP hs", "Active Vitamin B12", "Diamino-Oxidase (DAO)", "Моча: глюкоза"]) expect(labNameIn(other, "en"), other).toBeNull();
  });
});
