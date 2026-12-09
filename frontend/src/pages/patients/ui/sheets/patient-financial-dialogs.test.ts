import { describe, expect, it } from "vitest";

import { patientInvoiceStatusReasonTooShort } from "./patient-financial-dialogs";

describe("patientInvoiceStatusReasonTooShort (QA T4-14)", () => {
  it("blocks saving when a Storno or dunning block reason has fewer than 3 trimmed characters", () => {
    expect(patientInvoiceStatusReasonTooShort(true, "")).toBe(true);
    expect(patientInvoiceStatusReasonTooShort(true, "   ")).toBe(true);
    expect(patientInvoiceStatusReasonTooShort(true, "ab")).toBe(true);
    expect(patientInvoiceStatusReasonTooShort(true, " a ")).toBe(true);
  });

  it("allows saving once the reason reaches 3 trimmed characters or when no reason is required", () => {
    expect(patientInvoiceStatusReasonTooShort(true, "abc")).toBe(false);
    expect(patientInvoiceStatusReasonTooShort(true, "  Ошб  ")).toBe(false);
    expect(patientInvoiceStatusReasonTooShort(true, "Doppelt ausgestellt")).toBe(false);
    expect(patientInvoiceStatusReasonTooShort(false, "")).toBe(false);
    expect(patientInvoiceStatusReasonTooShort(false, "a")).toBe(false);
  });
});
