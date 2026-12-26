import { describe, expect, it } from "vitest";

import { labCategoryOf } from "./lab-categories";

const of = (analyte_name: string, unit = "", panel: string | null = null) => labCategoryOf({ analyte_name, unit, panel }, "de").key;

describe("laboratory categories", () => {
  it.each([
    ["blood", ["Leukozyten", "Erythrozyten", "Hämoglobin", "Haemoglobin (HGB)", "Hämatokrit", "Haematocrit (HCT)", "MCH (HbE)", "Mean Corpuscular Volume (MCV)", "Thrombozyten", "Platelets (PLT)", "Erythrozytenverteilungsbreite", "Red Cell Distribution Width (RDW-CV)", "Platelet Large Cell Ratio (P-LCR)", "Hb"]],
    ["clotting", ["Prothrombinzeit (Quick)", "INR (internat. normal. ratio)", "PTT (part. Thromboplastinzeit)", "D-Dimer"]],
    ["electrolytes", ["Natrium", "Potassium", "Corrected Calcium", "Magnesium intraerythrozytär", "Phosphat, anorganisch", "Zink i.B. (Zn, AAS)", "Selen (Se, AAS)", "Chloride"]],
    ["kidney", ["Kreatinin", "Creatinine", "GFR (CKD-EPI-Formel)", "eGFR", "Harnstoff", "Urea", "Uric Acid", "Cystatin C"]],
    ["diabetes", ["HbA1c (NGSP)", "Glucose venös (Plasma)"]],
    ["lipids", ["Cholesterin, Gesamt", "HDL-Cholesterin", "HDL", "Low Density Lipoproteins", "Triglyceride", "Lp (a)", "Apolipoprotein B", "Non HDL Cholesterol Calculation"]],
    ["liver", ["GOT (ASAT)", "Alanine AminoTransferase ALT", "gamma-GT", "Gamma-Glutamyltransferase GGT", "AP (Alkalische Phosphatase)", "Alkaline Phosphatase ALP", "CHE (Cholinesterase)", "LDH (Lactat-Dehydrogenase)", "Bilirubin"]],
    ["protein", ["Eiweiß, Gesamt", "Total Protein", "Albumin", "alpha-1-Globulin", "Globulin Calculation"]],
    ["pancreas", ["Lipase"]],
    ["thyroid", ["TSH", "FT3", "Free T4", "Thyroid Peroxidase Antibodies - TPO Ab", "Thyroglobulin Antibodies - TgAb"]],
    ["iron", ["Ferritin", "Transferrin-Sättigung", "Eisen", "Serum Iron"]],
    ["tumour", ["CEA", "TPSA", "FPSA", "QPSA"]],
    ["hormones", ["Testosteron gesamt", "Sex Hormone Binding Globulin (SHBG)", "Free Androgen Index - FAI", "Oestradiol", "Luteinizing Hormone", "FSH", "Prolactin", "Cortisol", "DHEA", "Parathormon", "Serotonin (HPLC)", "Testosterone to Cortisol Ratio Calculation"]],
    ["inflammation", ["CRP hs", "C-Reactive Protein CRP", "Interleukin 6"]],
    ["vitamins", ["Vitamin B12", "25-OH-Vitamin D", "Folsäure", "Folic Acid", "Vitamin H (Biotin)"]],
    ["heart", ["CK-MB", "CK (Creatinkinase)", "Total Creatine Kinase CK", "Myoglobin", "Troponin", "BNP", "Homocystein", "Homocysteine"]],
    ["antibodies", ["Immunglobulin G", "Ak g. Gliadin (GAF-3X, IgA EIA)", "Ak g. Gewebstransglutaminase I"]],
    ["infection", ["EBV-CA IgM-Ak (LIA)", "HBsAg"]],
  ])("%s", (key, analytes) => {
    expect(analytes.filter((analyte) => of(analyte) !== key).map((analyte) => `${analyte} → ${of(analyte)}`)).toEqual([]);
  });

  it("knows Russian names and abbreviations under any heading", () => {
    const of = (analyte_name: string, unit = "U/l", panel = "Биохимия") => labCategoryOf({ analyte_name, unit, panel }, "de").key;
    for (const name of ["ГГТ", "АЛТ", "АСТ (GOT)", "ЛДГ"]) expect(of(name), name).toBe("liver");
    expect([of("ТТГ", "mU/l"), of("СОЭ", "мм/ч"), of("СРБ", "mg/l"), of("АЧТВ", "sec"), of("МНО (INR)", ""), of("СКФ", "ml/min"), of("ПСА общий", "ng/ml"), of("ЛПНП", "mg/dl")])
      .toEqual(["thyroid", "inflammation", "inflammation", "clotting", "clotting", "kidney", "tumour", "lipids"]);
    expect([of("Моча: глюкоза", ""), of("Моча: белок", ""), of("Мочевина", "mmol/l"), of("Мочевая кислота", "mg/dl")]).toEqual(["urine", "urine", "kidney", "kidney"]);
  });

  it("tells shares from amounts and blood from urine", () => {
    expect(of("Lymphozyten", "%")).toBe("diffRelative");
    expect(of("Lymphocyte (LYM #)", "10^9/L")).toBe("diffAbsolute");
    expect(of("Procalcitonin (PCT)", "%")).toBe("blood");
    expect(of("Procalcitonin", "ng/ml")).toBe("inflammation");
    expect(of("Leukozyten", "/µl", "Urin")).toBe("urine");
  });

  it("does not follow a heading the analyte contradicts, and keeps one it does not know", () => {
    expect(of("Natrium", "mmol/l", "Hämatologie")).toBe("electrolytes");
    expect(of("Ananas", "kU/l", "Allergie Lebensmittel")).toBe("allergy");
    expect(labCategoryOf({ analyte_name: "Unbekannt", panel: "Sondergruppe" }, "ru")).toMatchObject({ label: "Sondergruppe", own: false });
    expect(labCategoryOf({ analyte_name: "Unbekannt", panel: "Labor" }, "ru").label).toBeNull();
  });
});
