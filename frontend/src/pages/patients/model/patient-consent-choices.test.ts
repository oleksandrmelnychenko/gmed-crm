import { describe, expect, it } from "vitest";

import { NO_CONSENT_FORM_CHOICES, type ConsentFormChoices } from "@/pages/patient-lead/lead-request-api";

import type { PatientConsentState } from "../data/patient-consent-choices-api";
import { consentDraftOf, coreConsentsMissing, draftChanged } from "./patient-consent-choices";

const CORE: Partial<ConsentFormChoices> = {
  agency_processing: true,
  doctors_to_agency: true,
  data_system: true,
};

function stateWith(choices: Partial<ConsentFormChoices> | null): PatientConsentState {
  const requested = choices
    ? {
      id: "synthetic-choice",
      choices: { ...NO_CONSENT_FORM_CHOICES, ...choices },
      recipients: [],
      disclosure_consent_given: false,
    }
    : null;
  return {
    patient_id: "synthetic-patient",
    version: "v1",
    max_recipients: 5,
    minor: false,
    can_edit: true,
    requested,
    effective: { choices: requested?.choices ?? NO_CONSENT_FORM_CHOICES, recipients: [] },
    pending: { options: [], recipients: [] },
    history: [],
    documents: [],
    disclosure_text: "",
  };
}

describe("coreConsentsMissing (QA T6-02)", () => {
  it("offers the three consents to a patient without a choice or with an older one lacking them", () => {
    expect(coreConsentsMissing(stateWith(null))).toBe(true);
    expect(coreConsentsMissing(stateWith({ channel_email: true }))).toBe(true);
    expect(coreConsentsMissing(stateWith({ ...CORE, doctors_to_agency: false }))).toBe(true);
  });

  it("does not offer them once given", () => {
    expect(coreConsentsMissing(stateWith({ ...CORE, channel_email: true }))).toBe(false);
  });
});

describe("draftChanged", () => {
  it("counts the three consents ticked in the editor as a change", () => {
    const state = stateWith({ channel_email: true });
    const draft = consentDraftOf(state);
    expect(draftChanged(draft, state)).toBe(false);
    expect(draftChanged({ ...draft, choices: { ...draft.choices, ...CORE } }, state)).toBe(true);
  });
});
