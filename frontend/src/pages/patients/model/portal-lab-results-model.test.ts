import { describe, expect, it } from "vitest";

import {
  buildLabAnalyteSeries,
  buildLabCategoryGroups,
  computeLabYAxisGeometry,
  parseLabReferenceRange,
  parseNumericLabValue,
  sortLabResultsFlat,
  type PortalLabResult,
} from "./portal-lab-results-model";
import { LAB_CATEGORY_IDS, labCategoryDecisions, labCategoryName } from "./lab-categories";

function makeLab(overrides: Partial<PortalLabResult> & { id: string; analyte_name: string }): PortalLabResult {
  return {
    measured_at: "2026-12-09T09:00:00Z",
    panel: null,
    laboratory_name: "Labor Musterstadt MVZ GmbH",
    result_text: "100",
    unit: "mg/dl",
    reference_text: "70-99",
    abnormal_flag: "normal",
    ...overrides,
  };
}

describe("portal lab results canonical category ordering", () => {
  it("orders the categories as the owner set them, whatever the sheet calls them", () => {
    const headings = ["Blutbild", "Differenzial Blutbild relativ", "Differenzial Blutbild absolut", "Gerinnung", "Elektrolyte", "Nierenwerte", "Diabetologie", "Lipide", "Leberwerte", "Pankreas", "Schilddrüse", "Eisenstoffwechsel", "Tumormarker", "Hormone", "Entzündungsparameter", "Vitamine", "Herzparameter", "Antikörper", "Infektion", "Urin"];
    const rows = headings.toReversed().map((panel, index) => makeLab({ id: `cat-${index}`, panel, analyte_name: `Marker ${index}` }));
    const own = LAB_CATEGORY_IDS.filter((id) => id !== "protein" && id !== "allergy");
    expect(buildLabCategoryGroups(rows, "de").map((group) => group.label)).toEqual(own.map((id) => labCategoryName(id, "de")));
  });

  it("follows what the office decided for an analyte", () => {
    const rows = [makeLab({ id: "a", analyte_name: "Sonderwert", panel: "Labor" })];
    expect(buildLabCategoryGroups(rows, "de")[0].label).toBe("Sonstige");
    const decisions = labCategoryDecisions([{ analyte_key: "sonderwert", kind: "amount", category: "hormones" }, { analyte_key: "x", kind: "amount", category: "gone" }]);
    expect(decisions.size).toBe(1);
    expect(buildLabCategoryGroups(rows, "de", decisions)[0].label).toBe("Hormone");
  });

  it("maps Russian and English panel names to canonical positions and puts uncategorized last", () => {
    const rows: PortalLabResult[] = [
      makeLab({ id: "u", panel: "Анализ мочи", analyte_name: "pH" }),
      makeLab({ id: "none", panel: null, analyte_name: "Custom" }),
      makeLab({ id: "inf", panel: "Инфекции", analyte_name: "HBsAg" }),
      makeLab({ id: "bio", panel: "Биохимия", analyte_name: "Glukose" }),
      makeLab({ id: "cbc", panel: "Общий анализ крови", analyte_name: "Hb" }),
      makeLab({ id: "thy", panel: "Щитовидная железа", analyte_name: "TSH" }),
      makeLab({ id: "coag", panel: "Коагулограмма", analyte_name: "INR" }),
    ];

    const grouped = buildLabCategoryGroups(rows, "ru");
    expect(grouped.map((g) => g.label)).toEqual([
      "Общий анализ крови",
      "Свёртываемость",
      "Углеводный обмен",
      "Щитовидная железа",
      "Инфекции",
      "Моча",
      "Другое",
    ]);
  });

  it("sorts flat lists by category, date, or analyte name", () => {
    const rows = [
      makeLab({ id: "1", panel: "Urin", analyte_name: "Leukozyten", measured_at: "2026-12-10T08:00:00Z" }),
      makeLab({ id: "2", panel: "Blutbild", analyte_name: "Hb", measured_at: "2026-11-01T08:00:00Z" }),
      makeLab({ id: "3", panel: "Leberwerte", analyte_name: "ALT", measured_at: "2026-12-12T08:00:00Z" }),
    ];

    expect(sortLabResultsFlat(rows, "category").map((r) => r.id)).toEqual(["2", "3", "1"]);
    expect(sortLabResultsFlat(rows, "date").map((r) => r.id)).toEqual(["3", "1", "2"]);
    expect(sortLabResultsFlat(rows, "analyte").map((r) => r.id)).toEqual(["3", "2", "1"]);
  });
});

describe("portal lab numeric and reference range parsing", () => {
  it("prefers DB numeric_result and parses German/Russian decimal strings", () => {
    expect(parseNumericLabValue({ numeric_result: 102, result_text: "102" })).toBe(102);
    expect(parseNumericLabValue({ numeric_result: "1.26", result_text: "1,26" })).toBe(1.26);
    expect(parseNumericLabValue({ result_text: "5,6 %" })).toBe(5.6);
    expect(parseNumericLabValue({ result_text: "< 0,5" })).toBe(0.5);
    expect(parseNumericLabValue({ result_text: "не обнаружен" })).toBeNull();
    expect(parseNumericLabValue({ result_text: "1:160" })).toBeNull();
  });

  it("parses two-sided, upper-only, and lower-only reference ranges", () => {
    expect(parseLabReferenceRange({ reference_low: 70, reference_high: 99, reference_text: null })).toEqual({
      low: 70,
      high: 99,
    });
    expect(parseLabReferenceRange({ reference_text: "0,70–1,20" })).toEqual({ low: 0.7, high: 1.2 });
    expect(parseLabReferenceRange({ reference_text: "< 5,7" })).toEqual({ low: null, high: 5.7 });
    expect(parseLabReferenceRange({ reference_text: "> 90" })).toEqual({ low: 90, high: null });
    expect(parseLabReferenceRange({ reference_text: "не обнаружен" })).toEqual({ low: null, high: null });
  });
});

describe("portal lab X/Y trend series and green reference band geometry", () => {
  it("builds chronological X/Y series and skips qualitative rows", () => {
    const rows = [
      makeLab({
        id: "g2",
        panel: "Diabetologie",
        analyte_name: "Glukose (nüchtern)",
        measured_at: "2026-12-09T09:00:00Z",
        result_text: "102",
        reference_text: "70-99",
        abnormal_flag: "high",
      }),
      makeLab({
        id: "g1",
        panel: "Diabetologie",
        analyte_name: "Glukose (nüchtern)",
        measured_at: "2026-09-01T09:00:00Z",
        result_text: "94",
        reference_text: "70-99",
        abnormal_flag: "normal",
      }),
      makeLab({
        id: "q1",
        panel: "Infektion",
        analyte_name: "HBsAg",
        result_text: "не обнаружен",
        unit: null,
        reference_text: "не обнаружен",
      }),
    ];

    const series = buildLabAnalyteSeries(rows, "ru");
    expect(series).toHaveLength(1);
    expect(series[0].points.map((p) => p.id)).toEqual(["g1", "g2"]);
    expect(series[0].points.map((p) => p.value)).toEqual([94, 102]);
    expect(series[0].referenceLow).toBe(70);
    expect(series[0].referenceHigh).toBe(99);
  });

  it("computes Y-axis domain and green reference band for two-sided, upper-only, and lower-only bounds", () => {
    const twoSided = computeLabYAxisGeometry({
      points: [{ value: 102 } as never, { value: 94 } as never],
      referenceLow: 70,
      referenceHigh: 99,
    });
    expect(twoSided.domainMin).toBeLessThan(70);
    expect(twoSided.domainMax).toBeGreaterThan(102);
    expect(twoSided.refBandLow).toBe(70);
    expect(twoSided.refBandHigh).toBe(99);

    const upperOnly = computeLabYAxisGeometry({
      points: [{ value: 5.6 } as never],
      referenceLow: null,
      referenceHigh: 5.7,
    });
    expect(upperOnly.refBandLow).toBe(upperOnly.domainMin);
    expect(upperOnly.refBandHigh).toBe(5.7);

    const lowerOnly = computeLabYAxisGeometry({
      points: [{ value: 68 } as never],
      referenceLow: 90,
      referenceHigh: null,
    });
    expect(lowerOnly.refBandLow).toBe(90);
    expect(lowerOnly.refBandHigh).toBe(lowerOnly.domainMax);
  });
});
