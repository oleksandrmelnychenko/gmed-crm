import { describe, expect, it } from "vitest";

import type { PatientVitalMeasurement } from "@/pages/patients/model/detail-resource-types";

import { buildPatientVitalPayload } from "./patient-vitals-sheet";

const baseForm = {
  measuredAt: "2026-10-10T10:00",
  bpSystolic: "120",
  bpDiastolic: "80",
  heartRate: "72",
  temperatureC: "36,6",
  oxygenSaturation: "98",
  respiratoryRate: "16",
  weightKg: "80",
  heightCm: "180",
  bmi: "",
  glucose: "",
  glucoseUnit: "mmol" as const,
  steps: "",
  sleepHours: "",
  waistCm: "",
  notes: "  Normal check  ",
};

describe("buildPatientVitalPayload", () => {
  it("omits provenance fields when updating an existing vital measurement", () => {
    const existing: PatientVitalMeasurement = {
      id: "vital-1",
      measured_at: "2026-10-10T08:00:00Z",
      bp_systolic: 120,
      bp_diastolic: 80,
      heart_rate: 72,
      temperature_c: 36.6,
      oxygen_saturation: 98,
      respiratory_rate: 16,
      weight_kg: 80,
      height_cm: 180,
      bmi: 24.7,
      notes: null,
      source_country: "DE",
      source_import_id: "import-1",
      source_candidate_id: null,
      source_page: 2,
      recorded_by_name: "Staff",
      created_at: "2026-10-10T08:00:00Z",
    };

    const payload = buildPatientVitalPayload(baseForm, "2026-10-10T08:00:00.000Z", existing);

    expect(payload).not.toHaveProperty("source_country");
    expect(payload).not.toHaveProperty("source_import_id");
    expect(payload).not.toHaveProperty("source_candidate_id");
    expect(payload).not.toHaveProperty("source_page");
    expect(payload).toMatchObject({
      measured_at: "2026-10-10T08:00:00.000Z",
      bp_systolic: 120,
      bp_diastolic: 80,
      heart_rate: 72,
      temperature_c: 36.6,
      oxygen_saturation: 98,
      respiratory_rate: 16,
      weight_kg: 80,
      height_cm: 180,
      bmi: 24.7,
      notes: "Normal check",
    });
  });

  it("omits undefined provenance fields on create without an existing measurement", () => {
    const payload = buildPatientVitalPayload(baseForm, "2026-10-10T08:00:00.000Z", null);

    expect(payload.source_country).toBeUndefined();
    expect(JSON.stringify(payload)).not.toContain("source_country");
    expect(payload.bmi).toBe(24.7);
  });

  it("sends blood sugar in mmol/l whichever unit was typed, with steps, sleep and waist", () => {
    const at = "2026-10-10T08:00:00.000Z";
    const typed = { ...baseForm, steps: "8200", sleepHours: "7,5", waistCm: "92" };
    expect(buildPatientVitalPayload({ ...typed, glucose: "5,4" }, at)).toMatchObject({
      glucose_mmol: 5.4, steps: 8200, sleep_hours: 7.5, waist_cm: 92,
    });
    expect(buildPatientVitalPayload({ ...typed, glucose: "90", glucoseUnit: "mgdl" }, at).glucose_mmol).toBeCloseTo(4.9956, 3);
    expect(buildPatientVitalPayload(baseForm, at).glucose_mmol).toBeUndefined();
  });

  it("keeps a stored blood sugar that was only shown in the other unit", () => {
    const stored = { id: "v", measured_at: "2026-10-10T08:00:00Z", created_at: "2026-10-10T08:00:00Z", glucose_mmol: 5.4 };
    const form = { ...baseForm, glucose: "97", glucoseUnit: "mgdl" as const };
    expect(buildPatientVitalPayload(form, stored.measured_at, stored).glucose_mmol).toBe(5.4);
  });

  it("counts the BMI anew when the weight of a stored measurement is corrected", () => {
    const stored = { id: "v", measured_at: "2026-10-10T00:00:00Z", created_at: "2026-10-10T08:00:00Z", weight_kg: 80, height_cm: 180, bmi: 24.7 };
    const bmi = (form: typeof baseForm) => buildPatientVitalPayload(form, "2026-10-10", stored).bmi;
    expect(bmi({ ...baseForm, bmi: "24.7", weightKg: "95" })).toBe(29.3);
    expect(bmi({ ...baseForm, bmi: "24.7" })).toBe(24.7);
    expect(bmi({ ...baseForm, bmi: "29", weightKg: "95" })).toBe(29);
  });
});
