import { describe, expect, it } from "vitest";

import {
  ALLERGY_CATEGORIES,
  CRITICAL_ALLERGY_CATEGORIES,
  allergyCategoryDefaultLabel,
  allergyCategoryLabel,
  allergyCategoryMeta,
  buildAllergyWarningsFromChecklist,
  createEmptyAllergyChecklistDraft,
  defaultAllergyLabelForCategory,
  isAllergyChecklistDraftValid,
  isCriticalAllergyCategory,
  normalizeAllergyCategory,
  resolveAllergyChecklistLabel,
  sortAllergiesCriticalFirst,
  splitAllergiesByPriority,
  NO_KNOWN_ALLERGIES_TEXT,
  isNoKnownAllergies,
  withoutNoKnownAllergies,
} from "./allergy-categories";
import { allergySeverityLabel } from "./allergy-severity";

describe("allergy-categories", () => {
  it("classifies the five medical categories as critical and other/null as non-critical", () => {
    expect(CRITICAL_ALLERGY_CATEGORIES).toEqual([
      "medication",
      "plaster",
      "contrast_media",
      "iodine",
      "latex",
    ]);
    expect(ALLERGY_CATEGORIES).toEqual([
      "medication",
      "plaster",
      "contrast_media",
      "iodine",
      "latex",
      "other",
    ]);

    for (const category of CRITICAL_ALLERGY_CATEGORIES) {
      expect(isCriticalAllergyCategory(category)).toBe(true);
    }
    expect(isCriticalAllergyCategory("other")).toBe(false);
    expect(isCriticalAllergyCategory(null)).toBe(false);
    expect(isCriticalAllergyCategory(undefined)).toBe(false);
    expect(isCriticalAllergyCategory("unknown")).toBe(false);
    expect(normalizeAllergyCategory("  CONTRAST_MEDIA ")).toBe("contrast_media");
    expect(normalizeAllergyCategory("pollen")).toBeNull();
  });

  it("localizes every allergy category in RU and DE", () => {
    expect(allergyCategoryLabel("medication", "ru")).toBe("Медикаменты");
    expect(allergyCategoryLabel("medication", "de")).toBe("Medikamente");
    expect(allergyCategoryLabel("plaster", "ru")).toBe("Пластырь");
    expect(allergyCategoryLabel("plaster", "de")).toBe("Pflaster");
    expect(allergyCategoryLabel("contrast_media", "ru")).toBe("Контрастное вещество");
    expect(allergyCategoryLabel("contrast_media", "de")).toBe("Kontrastmittel");
    expect(allergyCategoryLabel("iodine", "ru")).toBe("Йод");
    expect(allergyCategoryLabel("iodine", "de")).toBe("Jod");
    expect(allergyCategoryLabel("latex", "ru")).toBe("Латекс");
    expect(allergyCategoryLabel("latex", "de")).toBe("Latex");
    expect(allergyCategoryLabel("other", "ru")).toBe("Другие");
    expect(allergyCategoryLabel("other", "de")).toBe("Sonstige");
    expect(allergyCategoryLabel(null, "ru")).toBeNull();
  });

  it("sorts and splits medically critical allergies ahead of other and legacy entries", () => {
    const items = [
      { id: "pollen-1", label: "Берёза", allergy_category: "other" },
      { id: "legacy-1", label: "Арахис", allergy_category: null },
      { id: "latex-1", label: "Латекс", allergy_category: "latex" },
      { id: "med-1", label: "Пенициллин", allergy_category: "medication" },
      { id: "med-2", label: "Аспирин", allergy_category: "medication" },
      { id: "pollen-2", label: "Амброзия", allergy_category: "other" },
      { id: "km-1", label: "Йодсодержащее КВ", allergy_category: "contrast_media" },
    ];

    expect(sortAllergiesCriticalFirst(items).map((item) => item.id)).toEqual([
      "med-1",
      "med-2",
      "km-1",
      "latex-1",
      "pollen-1",
      "pollen-2",
      "legacy-1",
    ]);

    const split = splitAllergiesByPriority(items);
    expect(split.critical.map((item) => item.id)).toEqual(["med-1", "med-2", "km-1", "latex-1"]);
    expect(split.other.map((item) => item.id)).toEqual(["pollen-1", "pollen-2", "legacy-1"]);
  });

  it("defaults labels for 1-click categories and requires detail for medication and other", () => {
    expect(defaultAllergyLabelForCategory("medication", "ru")).toBeNull();
    expect(defaultAllergyLabelForCategory("other", "de")).toBeNull();
    expect(defaultAllergyLabelForCategory("plaster", "ru")).toBe("Пластырь");
    expect(defaultAllergyLabelForCategory("plaster", "de")).toBe("Pflaster");
    expect(defaultAllergyLabelForCategory("contrast_media", "ru")).toBe("Контрастное вещество");
    expect(defaultAllergyLabelForCategory("contrast_media", "de")).toBe("Kontrastmittel");
    expect(defaultAllergyLabelForCategory("iodine", "ru")).toBe("Йод");
    expect(defaultAllergyLabelForCategory("latex", "de")).toBe("Latex");

    expect(resolveAllergyChecklistLabel("medication", "   ", "ru")).toBeNull();
    expect(resolveAllergyChecklistLabel("medication", " Пенициллин ", "ru")).toBe("Пенициллин");
    expect(resolveAllergyChecklistLabel("iodine", "", "ru")).toBe("Йод");
    expect(resolveAllergyChecklistLabel("plaster", "Гипоаллергенный нетканый", "ru")).toBe(
      "Гипоаллергенный нетканый",
    );
  });

  it("validates and builds multi-category checklist submissions in clinical priority order", () => {
    const draft = createEmptyAllergyChecklistDraft();
    expect(isAllergyChecklistDraftValid(draft, "ru")).toBe(false);

    draft.medication.checked = true;
    expect(isAllergyChecklistDraftValid(draft, "ru")).toBe(false);

    draft.medication.detail = "  Penicillin  ";
    draft.medication.reaction = "  Анафилаксия ";
    draft.medication.severity = "life_threatening";
    draft.iodine.checked = true;
    draft.other.checked = true;
    expect(isAllergyChecklistDraftValid(draft, "ru")).toBe(false);

    draft.other.detail = "Берёзовая пыльца";
    expect(isAllergyChecklistDraftValid(draft, "ru")).toBe(true);

    expect(buildAllergyWarningsFromChecklist(draft, "ru")).toEqual([
      {
        kind: "allergie",
        allergy_category: "medication",
        label: "Penicillin",
        reaction: "Анафилаксия",
        severity: "life_threatening",
        note: null,
      },
      {
        kind: "allergie",
        allergy_category: "iodine",
        label: "Йод",
        reaction: null,
        severity: null,
        note: null,
      },
      {
        kind: "allergie",
        allergy_category: "other",
        label: "Берёзовая пыльца",
        reaction: null,
        severity: null,
        note: null,
      },
    ]);
  });

  it("localizes allergy categories, defaults, metadata, and severities in EN and ES", () => {
    expect(allergyCategoryLabel("medication", "en")).toBe("Medications");
    expect(allergyCategoryLabel("medication", "es")).toBe("Medicamentos");
    expect(allergyCategoryLabel("plaster", "en")).toBe("Adhesive plaster");
    expect(allergyCategoryLabel("plaster", "es")).toBe("Esparadrapo / Apósitos");
    expect(allergyCategoryLabel("contrast_media", "en")).toBe("Contrast media");
    expect(allergyCategoryLabel("contrast_media", "es")).toBe("Medio de contraste");
    expect(allergyCategoryLabel("iodine", "en")).toBe("Iodine");
    expect(allergyCategoryLabel("iodine", "es")).toBe("Yodo");
    expect(allergyCategoryLabel("latex", "en")).toBe("Latex");
    expect(allergyCategoryLabel("latex", "es")).toBe("Látex");
    expect(allergyCategoryLabel("other", "en")).toBe("Other");
    expect(allergyCategoryLabel("other", "es")).toBe("Otras");

    expect(allergyCategoryDefaultLabel("iodine", "en")).toBe("Iodine");
    expect(allergyCategoryDefaultLabel("iodine", "es")).toBe("Yodo");
    expect(allergyCategoryMeta("contrast_media")?.critical).toBe(true);
    expect(allergyCategoryMeta("unknown")).toBeNull();

    expect(allergySeverityLabel("mild", "en")).toBe("Mild");
    expect(allergySeverityLabel("mild", "es")).toBe("Leve");
    expect(allergySeverityLabel("moderate", "en")).toBe("Moderate");
    expect(allergySeverityLabel("moderate", "es")).toBe("Moderada");
    expect(allergySeverityLabel("severe", "en")).toBe("Severe");
    expect(allergySeverityLabel("severe", "es")).toBe("Grave");
    expect(allergySeverityLabel("life_threatening", "en")).toBe("Life-threatening");
    expect(allergySeverityLabel("life_threatening", "es")).toBe("Potencialmente mortal");
    expect(allergySeverityLabel("grave", "en")).toBe("Severe");
  });
});

describe("no known allergies (client list 2026-12-10)", () => {
  it("is its own entry and never counts as an allergy", () => {
    const none = { allergy_category: "none", label: "Keine bekannten Allergien" };
    const latex = { allergy_category: "latex", label: "Latex" };
    expect(isNoKnownAllergies(none)).toBe(true);
    expect(isNoKnownAllergies(latex)).toBe(false);
    expect(withoutNoKnownAllergies([none, latex])).toEqual([latex]);
    const split = splitAllergiesByPriority([none, latex]);
    expect(split.critical).toEqual([latex]);
    expect(split.other).toEqual([]);
    expect(NO_KNOWN_ALLERGIES_TEXT.de).toBe("Keine bekannten Allergien");
    expect(NO_KNOWN_ALLERGIES_TEXT.ru).toBe("Аллергий нет");
  });
});
