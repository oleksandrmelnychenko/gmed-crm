import { describe, expect, it } from "vitest";

import { emptyUploadForm, withDocumentCategory, withMedicalSpecialty } from "./document-model";
import {
  categoriesWithoutSpecialties,
  documentSpecialtyLabel,
  medicalSpecialtyOptions,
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

  it("lists the directory by name and keeps a switched-off entry only where it is chosen", () => {
    const directory: CategoryOption[] = [
      { key: "medical_lab", label: "Lab", label_de: "Laboratoriumsmedizin", label_ru: "Лабораторная медицина", level: "subcategory", parent_key: "medical" },
      { key: "medical_specialization_1", label: "New", label_de: "Zahnmedizin", label_ru: "Гнатология", level: "subcategory", parent_key: "medical" },
      { key: "medical_hamat", label: "Old", label_de: "Hämatologie", label_ru: "Гематология", level: "subcategory", parent_key: "medical", selectable: false },
    ];
    expect(medicalSpecialtyOptions(directory, "", "ru").map((item) => item.label)).toEqual(["Гнатология", "Лабораторная медицина"]);
    expect(medicalSpecialtyOptions(directory, "medical_hamat", "de").map((item) => item.label)).toEqual([
      "Hämatologie",
      "Laboratoriumsmedizin",
      "Zahnmedizin",
    ]);
  });

  it("shows a document's specialty as the directory names it", () => {
    const document = { medical_specialty: "medical_lab", medical_specialty_name_de: "Labor neu", medical_specialty_name_ru: "Лаборатория" };
    expect(documentSpecialtyLabel(document, "ru", (code) => code)).toBe("Лаборатория");
    expect(documentSpecialtyLabel(document, "de", (code) => code)).toBe("Labor neu");
    expect(documentSpecialtyLabel({ medical_specialty: null }, "de", (code) => code)).toBe("");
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
