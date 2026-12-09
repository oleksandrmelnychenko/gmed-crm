import { describe, expect, it } from "vitest";

import { withoutClearedUkrainianLanguage, withoutUnchangedClientFormAnswers } from "./lead-wizard";

describe("wizard autosave and the client's form", () => {
  it("leaves out client's-form answers the wizard did not change (QA 2026-11-10)", () => {
    const payload = {
      first_name: "Dorothea",
      has_insurance: null,
      insurance_type: null,
      phone: "+49 30 1234567",
      middle_name: "",
    };
    // Staff answered «Нет» in the client's form; the wizard's draft still holds the old empty
    // answer it loaded: it must not send it back over the stored one.
    const known = { has_insurance: null, insurance_type: null, phone: "+49 30 1234567", middle_name: "" };
    expect(withoutUnchangedClientFormAnswers(payload, known)).toEqual({ first_name: "Dorothea" });
    // A value staff changed in the wizard is sent.
    expect(withoutUnchangedClientFormAnswers({ ...payload, has_insurance: true }, known)).toMatchObject({ has_insurance: true });
    // Nothing known yet (a new lead): everything goes.
    expect(withoutUnchangedClientFormAnswers(payload, null)).toEqual(payload);
  });

  it("does not clear a stored Ukrainian language the wizard shows as none (owner 2026-12-09, QA T9-15)", () => {
    const payload = { city: "Potsdam", primary_language: "" };
    for (const stored of ["uk", "UA", "uk-UA", "ukrainian"]) {
      expect(withoutClearedUkrainianLanguage(payload, stored)).toEqual({ city: "Potsdam" });
    }
    // A language staff pick replaces it; an empty one still clears any other stored language.
    expect(withoutClearedUkrainianLanguage({ ...payload, primary_language: "ru" }, "uk")).toEqual({ city: "Potsdam", primary_language: "ru" });
    expect(withoutClearedUkrainianLanguage(payload, "fr")).toEqual(payload);
    expect(withoutClearedUkrainianLanguage(payload, null)).toEqual(payload);
  });
});
