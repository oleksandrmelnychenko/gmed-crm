import { describe, expect, it } from "vitest";

import { t as translateCatalog } from "@/lib/i18n";

import {
  CANONICAL_ROLE_LABEL_KEYS,
  formatRoleLabel,
  knownRoleLabel,
  type CanonicalRole,
} from "./role-labels";

const ALL_ROLES = Object.keys(CANONICAL_ROLE_LABEL_KEYS) as CanonicalRole[];

describe("role-labels (QA T2-26)", () => {
  it("maps every canonical internal role slug to its RU and DE catalog label", () => {
    for (const lang of ["ru", "de"] as const) {
      const tr = translateCatalog(lang);
      for (const role of ALL_ROLES) {
        const expected = tr[CANONICAL_ROLE_LABEL_KEYS[role]];
        expect(formatRoleLabel(role, lang)).toBe(expected);
        expect(formatRoleLabel(role, tr)).toBe(expected);
        expect(knownRoleLabel(role, lang)).toBe(expected);
        expect(expected).not.toBe(role);
      }
    }
  });

  it("preserves the deliberate canonical labels for interpreter and teamlead_interpreter", () => {
    expect(formatRoleLabel("interpreter", "ru")).toBe("Сотрудник");
    expect(formatRoleLabel("interpreter", "de")).toBe("Mitarbeitender");
    expect(formatRoleLabel("teamlead_interpreter", "ru")).toBe("Тимлид сотрудников");
    expect(formatRoleLabel("teamlead_interpreter", "de")).toBe("Teamlead Mitarbeitende");
    expect(formatRoleLabel("it_admin", "ru")).toBe("IT-администратор");
    expect(formatRoleLabel("it_admin", "de")).toBe("IT-Admin");
    expect(formatRoleLabel("patient_manager", "ru")).toBe("Менеджер пациентов");
    expect(formatRoleLabel("patient_manager", "de")).toBe("Patientenmanager");
    expect(formatRoleLabel("ceo_assistant", "ru")).toBe("Ассистент директора");
    expect(formatRoleLabel("ceo_assistant", "de")).toBe("CEO-Assistent");
  });

  it("normalizes whitespace, hyphen, casing, and legacy assistant alias", () => {
    expect(formatRoleLabel("Patient Manager", "ru")).toBe("Менеджер пациентов");
    expect(formatRoleLabel("it-admin", "de")).toBe("IT-Admin");
    expect(formatRoleLabel("CEO_ASSISTANT", "de")).toBe("CEO-Assistent");
    expect(formatRoleLabel("assistant", "ru")).toBe("Ассистент директора");
  });

  it("never leaks unknown raw role slugs", () => {
    expect(knownRoleLabel("custom_internal_role", "ru")).toBeUndefined();
    expect(formatRoleLabel("custom_internal_role", "ru")).toBe("Неизвестное значение");
    expect(formatRoleLabel("custom_internal_role", "de")).toBe("Unbekannter Wert");
    expect(formatRoleLabel("", "ru")).toBe("");
    expect(formatRoleLabel(null, "de", { empty: "—" })).toBe("—");
  });
});
