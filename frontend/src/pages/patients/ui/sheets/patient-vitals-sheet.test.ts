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
    const serialized = JSON.parse(JSON.stringify(payload)) as Record<string, unknown>;

    expect(serialized).not.toHaveProperty("source_country");
    expect(serialized.bmi).toBe(24.7);
  });
});
