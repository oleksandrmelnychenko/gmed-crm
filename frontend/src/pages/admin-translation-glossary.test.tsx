import { describe, expect, it } from "vitest";

import type { TranslationGlossaryEntry } from "@/pages/documents/data/translation-glossary-api";

import {
  DEFAULT_GLOSSARY_FILTERS,
  filterTranslationGlossaryEntries,
  glossarySummaryCounts,
  translationGlossaryPageCopy,
} from "./admin-translation-glossary";

const SAMPLE_ENTRIES: TranslationGlossaryEntry[] = [
  {
    id: "g-1",
    entry_kind: "abbreviation",
    source_language: "de",
    target_language: null,
    source_text: "Z.n.",
    target_text: "Zustand nach",
    case_sensitive: true,
    is_active: true,
    notes: "Standard clinical abbreviation",
    updated_at: "2026-12-09T10:00:00Z",
  },
  {
    id: "g-2",
    entry_kind: "term",
    source_language: "de",
    target_language: "ru",
    source_text: "Arztbrief",
    target_text: "Выписной эпикриз",
    case_sensitive: false,
    is_active: true,
    notes: "Preferred hospital phrasing",
    updated_at: "2026-12-09T11:00:00Z",
  },
  {
    id: "g-3",
    entry_kind: "heading",
    source_language: "de",
    target_language: "es",
    source_text: "Befund",
    target_text: "Informe clínico",
    case_sensitive: false,
    is_active: false,
    notes: null,
    updated_at: "2026-12-09T12:00:00Z",
  },
];

describe("AdminTranslationGlossaryPage model helpers", () => {
  it("computes accurate total, active, inactive, and per-kind counts", () => {
    expect(glossarySummaryCounts(SAMPLE_ENTRIES)).toEqual({
      total: 3,
      active: 2,
      inactive: 1,
      byKind: {
        term: 1,
        abbreviation: 1,
        heading: 1,
        rewrite: 0,
      },
    });
  });

  it("filters entries by kind, target language (including any/es), status, and search query", () => {
    expect(
      filterTranslationGlossaryEntries(SAMPLE_ENTRIES, DEFAULT_GLOSSARY_FILTERS),
    ).toHaveLength(3);

    expect(
      filterTranslationGlossaryEntries(SAMPLE_ENTRIES, {
        ...DEFAULT_GLOSSARY_FILTERS,
        entryKind: "abbreviation",
      }).map((item) => item.id),
    ).toEqual(["g-1"]);

    expect(
      filterTranslationGlossaryEntries(SAMPLE_ENTRIES, {
        ...DEFAULT_GLOSSARY_FILTERS,
        targetLanguage: "any",
      }).map((item) => item.id),
    ).toEqual(["g-1"]);

    expect(
      filterTranslationGlossaryEntries(SAMPLE_ENTRIES, {
        ...DEFAULT_GLOSSARY_FILTERS,
        targetLanguage: "es",
      }).map((item) => item.id),
    ).toEqual(["g-3"]);

    expect(
      filterTranslationGlossaryEntries(SAMPLE_ENTRIES, {
        ...DEFAULT_GLOSSARY_FILTERS,
        status: "inactive",
      }).map((item) => item.id),
    ).toEqual(["g-3"]);

    expect(
      filterTranslationGlossaryEntries(SAMPLE_ENTRIES, {
        ...DEFAULT_GLOSSARY_FILTERS,
        search: "эпикриз",
      }).map((item) => item.id),
    ).toEqual(["g-2"]);

    expect(
      filterTranslationGlossaryEntries(SAMPLE_ENTRIES, {
        ...DEFAULT_GLOSSARY_FILTERS,
        search: "clinical",
      }).map((item) => item.id),
    ).toEqual(["g-1"]);
  });

  it("exposes clear RU and DE helper copy explaining immediate translation effect", () => {
    const ru = translationGlossaryPageCopy("ru");
    const de = translationGlossaryPageCopy("de");

    expect(ru.helperBanner).toContain("Добавляйте медицинские аббревиатуры и фразы");
    expect(ru.helperBanner).toContain("сразу применяются ко всем новым автопереводам");
    expect(de.helperBanner).toContain("Fügen Sie medizinische Abkürzungen und Begriffe hinzu");
    expect(de.helperBanner).toContain("Regeln gelten sofort");
  });
});
