import { describe, expect, it } from "vitest";

import { labLooseKey } from "./lab-categories";
import { formatLabReference, formatLabResult } from "./lab-format";
import { labAliases, labCanonicalName } from "./lab-names";

describe("lab formats", () => {
  it("writes the same norm in the same way", () => {
    for (const text of ["<5.7", "< 5,7", "< 5.7"]) expect(formatLabReference(text, "de")).toBe("<5,7");
    expect(formatLabReference("<= 5.7", "de")).toBe("≤5,7");
    expect(formatLabReference("65 - 100", "ru")).toBe("65–100");
    expect(formatLabReference("70–99", "ru")).toBe("70–99");
    expect(formatLabReference("0.70 - 1.30", "en")).toBe("0.70–1.30");
    expect(formatLabReference("1.005 - 1.030", "de")).toBe("1.005–1.030");
    expect(formatLabReference(null, "de")).toBe("");
  });

  it("keeps the digits of a result and never turns thousands into decimals", () => {
    expect(formatLabResult({ result_text: "6.5", numeric_result: 6.5 }, "de")).toBe("6,5");
    expect(formatLabResult({ result_text: "15.10", numeric_result: 15.1 }, "ru")).toBe("15,10");
    expect(formatLabResult({ result_text: "1.379", numeric_result: 1379 }, "de")).toBe("1.379");
    expect(formatLabResult({ result_text: "1.379" }, "de")).toBe("1.379");
    expect(formatLabResult({ result_text: "< 0.05", numeric_result: 0.05 }, "de")).toBe("<0,05");
    expect(formatLabResult({ result_text: "negativ" }, "de")).toBe("negativ");
  });
});

describe("one name whatever the spelling", () => {
  const aliases = labAliases([
    { alias_key: "hba1c (ngsp)", alias_name: "HbA1c (NGSP)", target_name: "HbA1c" },
    { alias_key: "cholesterin, gesamt", alias_name: "Cholesterin, Gesamt", target_name: "Gesamtcholesterin" },
  ]);

  it.each([
    ["Hb A1c", "HbA1c"],
    ["V HbA1c (NGSP)", "HbA1c"],
    ["1 Cholesterin, Gesamt", "Gesamtcholesterin"],
    ["Cholesterin gesamt", "Gesamtcholesterin"],
    ["CRP hs", "CRP hs"],
  ])("%s", (printed, name) => {
    expect(labCanonicalName(printed, aliases)).toBe(name);
  });

  it("ignores blanks and signs only", () => {
    expect(labLooseKey("Hb A1c:")).toBe(labLooseKey("HbA1c"));
    expect(labLooseKey("Vitamin B12")).not.toBe(labLooseKey("Vitamin B1"));
  });
});
