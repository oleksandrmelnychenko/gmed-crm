import { describe, expect, it } from "vitest";

import { normalizePatientVaccinations } from "@/pages/patients/data/patient-vaccinations";
import {
  VACCINATION_DISEASES,
  cleanVaccinationInput,
  emptyVaccinationInput,
  sameVaccinationInput,
  vaccinationDiseaseLabel,
  vaccinationDiseaseName,
  vaccinationDoseProgress,
  vaccinationStatusName,
  vaccinationDoseLabel,
  vaccinationInputProblems,
  vaccinationSourceLabel,
  vaccinationStatusLabel,
  vaccineSuggestions,
} from "./vaccinations";

const today = "2026-12-10";

describe("vaccination model", () => {
  it("names diseases and statuses in all portal languages and shows the dose progress", () => {
    for (const disease of VACCINATION_DISEASES) {
      for (const lang of ["ru", "de", "en", "es"] as const) expect(disease[lang].trim()).not.toBe("");
    }
    expect(vaccinationDiseaseName("measles", null, "en")).toBe("Measles");
    expect(vaccinationDiseaseName("other", " Q-Fieber ", "es")).toBe("Q-Fieber");
    expect(vaccinationStatusName("incomplete", "es")).toBe("Incompleta");
    expect(vaccinationDoseProgress({ primary_done: 2, required_doses: 3, seasonal: false }, "de")).toBe("2/3");
    expect(vaccinationDoseProgress({ primary_done: 1, required_doses: 1, seasonal: true }, "ru")).toBe("Ежегодно");
    expect(vaccinationDoseProgress({ primary_done: 0, required_doses: 0, seasonal: false }, "de")).toBe("—");
  });

  it("lists every disease once, other last, with Russian and German names", () => {
    const values = VACCINATION_DISEASES.map((item) => item.value);
    expect(new Set(values).size).toBe(values.length);
    expect(values.at(-1)).toBe("other");
    for (const item of VACCINATION_DISEASES) {
      expect(item.ru.trim()).not.toBe("");
      expect(item.de.trim()).not.toBe("");
    }
  });

  it("labels diseases, doses, sources and statuses in both languages", () => {
    expect(vaccinationDiseaseLabel("measles", null, "de")).toBe("Masern");
    expect(vaccinationDiseaseLabel("measles", null, "ru")).toBe("Корь");
    expect(vaccinationDiseaseLabel("other", " Q-Fieber ", "de")).toBe("Q-Fieber");
    expect(vaccinationDoseLabel("booster", "de")).toBe("Auffrischung");
    expect(vaccinationDoseLabel("primary_2", "ru")).toBe("Базовая иммунизация 2");
    expect(vaccinationSourceLabel("patient_statement", "de")).toBe("Mündliche Patientenangabe");
    expect(vaccinationSourceLabel(null, "de")).toBeNull();
    expect(vaccinationStatusLabel("not_vaccinated", "de")).toBe("Nicht geimpft");
    expect(vaccinationStatusLabel("incomplete", "ru")).toBe("Неполная");
    expect(vaccineSuggestions("tetanus")).toContain("Boostrix");
    expect(vaccineSuggestions("other")).toEqual([]);
  });

  it("reports what blocks saving", () => {
    expect(vaccinationInputProblems(emptyVaccinationInput(), today)).toEqual(["disease", "date", "dose"]);
    const base = { ...emptyVaccinationInput(), disease: "tetanus", vaccinated_on: "2026-01-02", dose_type: "booster" as const };
    expect(vaccinationInputProblems(base, today)).toEqual([]);
    expect(vaccinationInputProblems({ ...base, vaccinated_on: "2026-12-11" }, today)).toEqual(["future"]);
    expect(vaccinationInputProblems({ ...base, disease: "other", disease_other: "  " }, today)).toEqual(["disease_other"]);
    expect(vaccinationInputProblems({ ...base, next_booster_due: "2025-01-01" }, today)).toEqual(["booster_before_date"]);
  });

  it("cleans texts and drops the free disease name of a listed disease", () => {
    const cleaned = cleanVaccinationInput({
      ...emptyVaccinationInput(),
      disease: "tetanus",
      disease_other: "left over",
      vaccine_name: "  Boostrix ",
      lot_number: " ",
      note: "",
    });
    expect(cleaned.disease_other).toBeNull();
    expect(cleaned.vaccine_name).toBe("Boostrix");
    expect(cleaned.lot_number).toBeNull();
    expect(cleaned.note).toBeNull();
    expect(sameVaccinationInput(emptyVaccinationInput(), { ...emptyVaccinationInput(), note: "  " })).toBe(true);
    expect(sameVaccinationInput(emptyVaccinationInput(), { ...emptyVaccinationInput(), note: "x" })).toBe(false);
  });

  it("reads a partial answer as empty lists", () => {
    expect(normalizePatientVaccinations([])).toEqual({ items: [], overview: [], updated_at: null });
    expect(normalizePatientVaccinations(null)).toEqual({ items: [], overview: [], updated_at: null });
    expect(normalizePatientVaccinations({ items: [{ id: "a" }], updated_at: "2026-12-10T10:00:00Z" }).items).toHaveLength(1);
  });
});
