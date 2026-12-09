import { afterEach, describe, expect, it, vi } from "vitest";

const state = vi.hoisted(() => ({ lang: "ru" as "ru" | "de" }));

vi.mock("@/lib/i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/i18n")>();
  return {
    ...actual,
    getLang: () => state.lang,
  };
});

import { roleLabel, staffLabel } from "./labels";

describe("appointments roleLabel and staffLabel (QA T2-26)", () => {
  afterEach(() => {
    state.lang = "ru";
  });

  it("uses canonical RU and DE role labels for every staff role without leaking raw slugs", () => {
    state.lang = "ru";
    expect(roleLabel("ceo")).toBe("Генеральный директор");
    expect(roleLabel("ceo_assistant")).toBe("Ассистент директора");
    expect(roleLabel("patient_manager")).toBe("Менеджер пациентов");
    expect(roleLabel("teamlead_interpreter")).toBe("Тимлид сотрудников");
    expect(roleLabel("interpreter")).toBe("Сотрудник");
    expect(roleLabel("concierge")).toBe("Консьерж");
    expect(roleLabel("billing")).toBe("Бухгалтерия");
    expect(roleLabel("sales")).toBe("Отдел продаж");
    expect(roleLabel("it_admin")).toBe("IT-администратор");
    expect(roleLabel("patient")).toBe("Пациент");
    expect(roleLabel("raw_unknown_role")).toBe("Неизвестное значение");
    expect(staffLabel({ name: "Anna", role: "interpreter" })).toBe("Anna · Сотрудник");

    state.lang = "de";
    expect(roleLabel("ceo")).toBe("CEO");
    expect(roleLabel("ceo_assistant")).toBe("CEO-Assistent");
    expect(roleLabel("patient_manager")).toBe("Patientenmanager");
    expect(roleLabel("teamlead_interpreter")).toBe("Teamlead Mitarbeitende");
    expect(roleLabel("interpreter")).toBe("Mitarbeitender");
    expect(roleLabel("it_admin")).toBe("IT-Admin");
    expect(roleLabel("raw_unknown_role")).toBe("Unbekannter Wert");
    expect(staffLabel({ name: "Anna", role: "teamlead_interpreter" })).toBe(
      "Anna · Teamlead Mitarbeitende",
    );
  });
});
