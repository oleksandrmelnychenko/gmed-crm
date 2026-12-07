import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import {
  InterpreterSelfProfileCard,
  filterActiveInterpreterLanguages,
  formatInterpreterSelfDate,
  formatInterpreterSelfLanguage,
  formatInterpreterWeeklyHours,
  interpreterConfidentialityLabel,
  interpreterLanguageProficiencyLabel,
  interpreterSelfStatusLabel,
  interpreterSelfStatusTone,
  type InterpreterSelfLanguage,
  type InterpreterSelfProfile,
} from "./account";

describe("InterpreterSelfProfile languages", () => {
  it("filters out inactive languages and keeps active or unspecified ones", () => {
    const languages: InterpreterSelfLanguage[] = [
      { id: "1", language_code: "de", proficiency: "fluent", cefr_level: "C1", is_active: true },
      { id: "2", language_code: "fr", proficiency: "basic", cefr_level: "A2", is_active: false },
      { id: "3", language_code: "ru", proficiency: "native", cefr_level: null, is_active: undefined },
    ];

    expect(filterActiveInterpreterLanguages(languages).map((item) => item.id)).toEqual(["1", "3"]);
  });

  it("localizes every backend proficiency level in Russian and German", () => {
    const expected: Record<string, { ru: string; de: string }> = {
      native: { ru: "Родной", de: "Muttersprache" },
      fluent: { ru: "Свободно", de: "Fließend" },
      working: { ru: "Рабочий", de: "Arbeitssicher" },
      basic: { ru: "Базовый", de: "Basis" },
      unknown: { ru: "Неизвестно", de: "Unbekannt" },
    };

    for (const [code, labels] of Object.entries(expected)) {
      expect(interpreterLanguageProficiencyLabel(code, "ru")).toBe(labels.ru);
      expect(interpreterLanguageProficiencyLabel(code, "de")).toBe(labels.de);
    }

    expect(interpreterLanguageProficiencyLabel("unrecognized_code", "ru")).toBeNull();
    expect(interpreterLanguageProficiencyLabel("", "de")).toBeNull();
    expect(interpreterLanguageProficiencyLabel(null, "ru")).toBeNull();
  });

  it("formats language code, optional label, localized proficiency, and CEFR level cleanly", () => {
    expect(
      formatInterpreterSelfLanguage(
        { id: "1", language_code: "de", language_label: null, proficiency: "fluent", cefr_level: "c1", is_active: true },
        "ru",
      ),
    ).toBe("DE · Свободно · C1");

    expect(
      formatInterpreterSelfLanguage(
        { id: "1", language_code: "de", language_label: null, proficiency: "fluent", cefr_level: "c1", is_active: true },
        "de",
      ),
    ).toBe("DE · Fließend · C1");

    expect(
      formatInterpreterSelfLanguage(
        { id: "2", language_code: "de", language_label: "Deutsch", proficiency: "native", cefr_level: "C2", is_active: true },
        "de",
      ),
    ).toBe("DE (Deutsch) · Muttersprache · C2");

    // Duplicate label equal to the code is not repeated.
    expect(
      formatInterpreterSelfLanguage(
        { id: "3", language_code: "de", language_label: "de", proficiency: "unknown", cefr_level: "C2", is_active: true },
        "ru",
      ),
    ).toBe("DE · C2");

    expect(
      formatInterpreterSelfLanguage(
        { id: "4", language_code: "en", language_label: null, proficiency: "unknown", cefr_level: null, is_active: true },
        "ru",
      ),
    ).toBe("EN · Неизвестно");

    expect(
      formatInterpreterSelfLanguage(
        { id: "4", language_code: "en", language_label: null, proficiency: "unknown", cefr_level: null, is_active: true },
        "de",
      ),
    ).toBe("EN · Unbekannt");
  });
});

describe("InterpreterSelfProfile weekly hours", () => {
  it("reads top-level weeklyCapacityHours and falls back to availability.weeklyHours", () => {
    expect(formatInterpreterWeeklyHours({ weeklyCapacityHours: 32 }, "ru")).toBe("32 ч");
    expect(formatInterpreterWeeklyHours({ weeklyCapacityHours: 32 }, "de")).toBe("32 Std.");
    expect(formatInterpreterWeeklyHours({ weeklyCapacityHours: 37.5 }, "ru")).toBe("37,5 ч");
    expect(formatInterpreterWeeklyHours({ weeklyCapacityHours: "37.5" }, "de")).toBe("37,5 Std.");
    expect(
      formatInterpreterWeeklyHours({ weeklyCapacityHours: 40, availability: { weeklyHours: 20 } }, "ru"),
    ).toBe("40 ч");
    expect(
      formatInterpreterWeeklyHours({ weeklyCapacityHours: null, availability: { weeklyHours: 24 } }, "de"),
    ).toBe("24 Std.");
    expect(
      formatInterpreterWeeklyHours({ weeklyCapacityHours: "", availability: { weeklyHours: "18" } }, "ru"),
    ).toBe("18 ч");
    expect(formatInterpreterWeeklyHours({ weeklyCapacityHours: null, availability: { weeklyHours: "" } }, "ru")).toBeNull();
    expect(formatInterpreterWeeklyHours({ weeklyCapacityHours: Number.NaN }, "de")).toBeNull();
  });
});

describe("InterpreterSelfProfile status, confidentiality, and dates", () => {
  it("localizes every interpreter status in Russian and German", () => {
    const expected: Record<string, { ru: string; de: string }> = {
      active: { ru: "Активен", de: "Aktiv" },
      vacation: { ru: "В отпуске", de: "Im Urlaub" },
      sick: { ru: "На больничном", de: "Krankgemeldet" },
      inactive: { ru: "Неактивен", de: "Inaktiv" },
      training: { ru: "Обучение", de: "Training" },
      blocked: { ru: "Заблокирован", de: "Gesperrt" },
      terminated: { ru: "Уволен", de: "Beendet" },
    };

    for (const [status, labels] of Object.entries(expected)) {
      expect(interpreterSelfStatusLabel(status, "ru")).toBe(labels.ru);
      expect(interpreterSelfStatusLabel(status, "de")).toBe(labels.de);
    }

    expect(interpreterSelfStatusLabel(null, "ru")).toBe("—");
    expect(interpreterSelfStatusLabel("", "de")).toBe("—");
    expect(interpreterSelfStatusTone("active")).toBe("success");
    expect(interpreterSelfStatusTone("blocked")).toBe("error");
    expect(interpreterSelfStatusTone("terminated")).toBe("error");
    expect(interpreterSelfStatusTone("training")).toBe("warning");
    expect(interpreterSelfStatusTone("inactive")).toBe("neutral");
  });

  it("localizes confidentiality status instead of printing raw enum values", () => {
    expect(interpreterConfidentialityLabel("signed", "ru")).toBe("Подписано");
    expect(interpreterConfidentialityLabel("signed", "de")).toBe("Unterzeichnet");
    expect(interpreterConfidentialityLabel("missing", "ru")).toBe("Отсутствует");
    expect(interpreterConfidentialityLabel("missing", "de")).toBe("Fehlt");
    expect(interpreterConfidentialityLabel("pending", "ru")).toBe("Ожидает");
    expect(interpreterConfidentialityLabel("pending", "de")).toBe("Ausstehend");
    expect(interpreterConfidentialityLabel("", "ru")).toBeNull();
    expect(interpreterConfidentialityLabel(null, "de")).toBeNull();
  });

  it("formats calendar dates and timestamps as DD.MM.YYYY with fallback", () => {
    expect(formatInterpreterSelfDate("2026-12-31")).toBe("31.12.2026");
    expect(formatInterpreterSelfDate("2026-04-05")).toBe("05.04.2026");
    expect(formatInterpreterSelfDate("2026-06-15T10:00:00Z")).toBe("15.06.2026");
    expect(formatInterpreterSelfDate("unbefristet")).toBe("unbefristet");
    expect(formatInterpreterSelfDate("   ")).toBeNull();
    expect(formatInterpreterSelfDate(null)).toBeNull();
  });
});

describe("InterpreterSelfProfileCard rendering", () => {
  const sampleProfile: InterpreterSelfProfile = {
    status: "blocked",
    workLocations: ["München"],
    workCountries: ["DE"],
    weeklyCapacityHours: 35,
    workPermitValidUntil: "2027-03-15",
    compliance: {
      gdprTrainingAt: "2026-01-20",
      confidentialityStatus: "signed",
    },
  };

  const sampleLanguages: InterpreterSelfLanguage[] = [
    {
      id: "lang-1",
      language_code: "de",
      language_label: null,
      proficiency: "fluent",
      cefr_level: "C1",
      specialization: "Onkologie",
      is_active: true,
    },
    {
      id: "lang-2",
      language_code: "it",
      language_label: "Italiano",
      proficiency: "working",
      cefr_level: "B2",
      specialization: null,
      is_active: false,
    },
  ];

  it("renders localized RU profile values without raw enum codes or ISO dates", () => {
    const html = renderToStaticMarkup(
      <InterpreterSelfProfileCard profile={sampleProfile} languages={sampleLanguages} lang="ru" />,
    );

    expect(html).toContain("Заблокирован");
    expect(html).toContain("DE · Свободно · C1");
    expect(html).not.toContain("Italiano");
    expect(html).not.toContain("fluent");
    expect(html).not.toContain("blocked");
    expect(html).toContain("35 ч");
    expect(html).not.toContain("35 h");
    expect(html).toContain("15.03.2027");
    expect(html).toContain("20.01.2026");
    expect(html).not.toContain("2027-03-15");
    expect(html).not.toContain("2026-01-20");
    expect(html).toContain("Подписано");
    expect(html).not.toContain(">signed<");
  });

  it("renders localized DE profile values and dash when all languages are inactive", () => {
    const html = renderToStaticMarkup(
      <InterpreterSelfProfileCard
        profile={{
          ...sampleProfile,
          status: "terminated",
          compliance: { ...sampleProfile.compliance, confidentialityStatus: "missing" },
        }}
        languages={[sampleLanguages[1]]}
        lang="de"
      />,
    );

    expect(html).toContain("Beendet");
    expect(html).not.toContain("terminated");
    expect(html).toContain("35 Std.");
    expect(html).toContain("Fehlt");
    expect(html).not.toContain(">missing<");
    expect(html).not.toContain("Italiano");
    expect(html).toContain("<span>—</span>");
  });
});
