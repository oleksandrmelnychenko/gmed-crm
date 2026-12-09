import { describe, expect, it } from "vitest";

import { dateEntryRefusalText } from "./date-entry";

describe("a date the field refused is named (QA 2026-11-10, D-05)", () => {
  it("says a future date is not allowed instead of booking today", () => {
    expect(dateEntryRefusalText("maxDate", "ru")).toBe("Дата в будущем не допускается.");
    expect(dateEntryRefusalText("disableFuture", "de")).toBe(
      "Ein Datum in der Zukunft ist nicht zulässig.",
    );
  });

  it("names a date before the earliest day and an unfinished one", () => {
    expect(dateEntryRefusalText("minDate", "ru")).toContain("раньше");
    expect(dateEntryRefusalText("outOfRange", "de")).toContain("außerhalb");
    expect(dateEntryRefusalText("invalidDate", "ru")).toContain("не полностью");
  });

  it("names the allowed day when the field knows it (QA T5-42)", () => {
    const bounds = { min: "2026-12-05", max: "2026-12-09" };
    expect(dateEntryRefusalText("minDate", "ru", bounds)).toBe("Дата не может быть раньше 05.12.2026.");
    expect(dateEntryRefusalText("minDate", "de", bounds)).toBe("Das Datum darf nicht vor dem 05.12.2026 liegen.");
    expect(dateEntryRefusalText("maxDate", "ru", bounds)).toBe("Дата в будущем не допускается. Не позже 09.12.2026.");
    expect(dateEntryRefusalText("outOfRange", "de", bounds)).toContain("05.12.2026 – 09.12.2026");
    expect(dateEntryRefusalText("minDate", "ru", { min: "" })).toBe("Дата раньше самой ранней допустимой.");
  });

  it("is silent for an accepted date", () => {
    expect(dateEntryRefusalText(null, "ru")).toBeNull();
    expect(dateEntryRefusalText("", "de")).toBeNull();
  });
});
