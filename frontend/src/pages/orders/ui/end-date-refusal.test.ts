import { describe, expect, it } from "vitest";

import { endDateRefusalText } from "./end-date-refusal";

describe("end date refusal", () => {
  it("says why the field did not take the typed day, in the UI language", () => {
    expect(endDateRefusalText(null, "ru")).toBeNull();
    expect(endDateRefusalText("minDate", "ru")).toBe("Дата окончания раньше начала");
    expect(endDateRefusalText("minDate", "de")).toBe("Das Enddatum liegt vor dem Beginn");
    expect(endDateRefusalText("maxDate", "ru")).toBe("Приём длится не дольше 60 дней");
    expect(endDateRefusalText("maxDate", "de")).toBe("Ein Termin dauert höchstens 60 Tage");
    // An unfinished or impossible date.
    expect(endDateRefusalText("invalidDate", "ru")).toBe("Дата окончания введена не полностью");
    expect(endDateRefusalText("invalidDate", "de")).toBe("Das Enddatum ist unvollständig");
  });
});
