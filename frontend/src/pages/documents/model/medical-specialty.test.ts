import { describe, expect, it } from "vitest";

import { emptyUploadForm, withDocumentCategory, withMedicalSpecialty } from "./document-model";
import {
  categoriesWithoutSpecialties,
  medicalSpecialties,
  specialtyOfCategory,
} from "./medical-specialty";
import type { CategoryOption } from "./types";

const categories: CategoryOption[] = [
  { key: "finance", label: "Финансы", level: "category", parent_key: null },
  { key: "medical", label: "Медицинское", level: "category", parent_key: null, is_medical: true },
  { key: "medical_prescription", label: "Рецепт", level: "type", parent_key: "medical", is_medical: true },
  { key: "medical_derma", label: "Дерматология", level: "subcategory", parent_key: "medical", is_medical: true, sort_order: 2 },
  { key: "medical_lab", label: "Лабор", level: "subcategory", parent_key: "medical", is_medical: true, sort_order: 1 },
  { key: "medical_lab_results", label: "Лабораторные результаты", level: "type", parent_key: "medical_lab", is_medical: true },
];

describe("medical specialty as its own field (owner 2026-12-13)", () => {
  it("keeps specialties out of the category picker and LAB types under MED", () => {
    const picker = categoriesWithoutSpecialties(categories);
    expect(picker.map((item) => item.key)).toEqual([
      "finance",
      "medical",
      "medical_prescription",
      "medical_lab_results",
    ]);
    expect(picker.find((item) => item.key === "medical_lab_results")?.parent_key).toBe("medical");
  });

  it("lists the specialties in dictionary order", () => {
    expect(medicalSpecialties(categories).map((item) => item.key)).toEqual(["medical_lab", "medical_derma"]);
  });

  it("names the specialty of a LAB type, and none for a plain type", () => {
    expect(specialtyOfCategory("medical_lab_results", categories)).toBe("medical_lab");
    expect(specialtyOfCategory("medical_prescription", categories)).toBeNull();
    expect(specialtyOfCategory("finance", categories)).toBeNull();
  });

  it("a chosen specialty makes the document medical, a LAB type fills an empty specialty", () => {
    const form = withMedicalSpecialty(emptyUploadForm(), "medical_derma");
    expect(form).toMatchObject({ medicalSpecialty: "medical_derma", isMedical: true, accessCategory: "medical" });
    expect(withDocumentCategory(form, "medical_lab_results", categories).medicalSpecialty).toBe("medical_derma");
    expect(withDocumentCategory(emptyUploadForm(), "medical_lab_results", categories).medicalSpecialty).toBe(
      "medical_lab",
    );
    expect(withMedicalSpecialty(form, "").medicalSpecialty).toBe("");
  });
});
