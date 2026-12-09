import { describe, expect, it } from "vitest";

import { ApiRequestError } from "@/lib/api";

import {
  canManageTranslationGlossary,
  canViewTranslationGlossary,
  entryKindRequiresTargetLanguage,
  localizeTranslationGlossaryError,
  normalizeGlossaryLanguage,
  translationGlossaryKindLabel,
  translationGlossaryLanguageLabel,
  validateTranslationGlossaryForm,
} from "./translation-glossary-api";

describe("translation-glossary-api helpers", () => {
  it("enforces view and manage role matrices", () => {
    for (const role of [
      "ceo",
      "ceo_assistant",
      "patient_manager",
      "teamlead_interpreter",
      "interpreter",
      "it_admin",
    ]) {
      expect(canViewTranslationGlossary(role), role).toBe(true);
    }
    for (const role of ["billing", "sales", "concierge", "patient", null, undefined]) {
      expect(canViewTranslationGlossary(role), String(role)).toBe(false);
    }

    for (const role of [
      "ceo",
      "patient_manager",
      "teamlead_interpreter",
      "it_admin",
    ]) {
      expect(canManageTranslationGlossary(role), role).toBe(true);
    }
    for (const role of ["ceo_assistant", "interpreter", "billing", "patient", null]) {
      expect(canManageTranslationGlossary(role), String(role)).toBe(false);
    }
  });

  it("distinguishes target-language requirements and normalizes languages", () => {
    expect(entryKindRequiresTargetLanguage("term")).toBe(true);
    expect(entryKindRequiresTargetLanguage("heading")).toBe(true);
    expect(entryKindRequiresTargetLanguage("abbreviation")).toBe(false);
    expect(entryKindRequiresTargetLanguage("rewrite")).toBe(false);

    expect(normalizeGlossaryLanguage("ES")).toBe("es");
    expect(normalizeGlossaryLanguage("ua")).toBe("uk");
    expect(normalizeGlossaryLanguage("fr", "ru")).toBe("ru");
    expect(normalizeGlossaryLanguage(null)).toBe("de");
  });

  it("validates glossary form inputs with localized RU/DE messages", () => {
    expect(
      validateTranslationGlossaryForm(
        {
          entry_kind: "term",
          source_language: "de",
          target_language: "ru",
          source_text: "  ",
          target_text: "Заключение",
          notes: "",
        },
        "ru",
      ),
    ).toContain("Введите исходный термин");

    expect(
      validateTranslationGlossaryForm(
        {
          entry_kind: "term",
          source_language: "de",
          target_language: "",
          source_text: "Befund",
          target_text: "Заключение",
          notes: "",
        },
        "de",
      ),
    ).toContain("Zielsprache");

    expect(
      validateTranslationGlossaryForm(
        {
          entry_kind: "abbreviation",
          source_language: "de",
          target_language: "",
          source_text: "Z.n.",
          target_text: "Zustand nach",
          notes: "Standard",
        },
        "de",
      ),
    ).toBeNull();
  });

  it("localizes duplicate, forbidden, not-found, validation, and generic errors without leaking raw English", () => {
    const duplicate = new ApiRequestError("Duplicate glossary entry", {
      status: 409,
      code: "translation_glossary_duplicate",
    });
    expect(localizeTranslationGlossaryError(duplicate, "ru")).toContain(
      "уже существует в глоссарии",
    );
    expect(localizeTranslationGlossaryError(duplicate, "de")).toContain(
      "existiert bereits ein Glossareintrag",
    );

    const forbidden = new ApiRequestError("Forbidden", { status: 403 });
    expect(localizeTranslationGlossaryError(forbidden, "ru")).toContain("Недостаточно прав");
    expect(localizeTranslationGlossaryError(forbidden, "de")).toContain("keine Berechtigung");

    const notFound = new ApiRequestError("Not found", { status: 404 });
    expect(localizeTranslationGlossaryError(notFound, "ru")).toContain("не найдена");

    const missingTarget = new ApiRequestError(
      "target_language is required for term",
      { status: 422 },
    );
    expect(localizeTranslationGlossaryError(missingTarget, "de")).toContain("Zielsprache");

    const unexpected = new Error("Internal database connection reset");
    const ruMsg = localizeTranslationGlossaryError(unexpected, "ru");
    const deMsg = localizeTranslationGlossaryError(unexpected, "de");
    expect(ruMsg).not.toContain("database");
    expect(deMsg).not.toContain("database");
  });

  it("provides localized RU/DE labels for kinds and languages including es", () => {
    expect(translationGlossaryKindLabel("abbreviation", "ru")).toBe("Аббревиатура");
    expect(translationGlossaryKindLabel("rewrite", "de")).toBe("Umformulierung");
    expect(translationGlossaryLanguageLabel("es", "ru")).toBe("Испанский (ES)");
    expect(translationGlossaryLanguageLabel("es", "de")).toBe("Spanisch (ES)");
    expect(translationGlossaryLanguageLabel(null, "ru")).toBe("Все целевые языки");
    expect(translationGlossaryLanguageLabel(null, "de")).toBe("Alle Zielsprachen");
  });
});
