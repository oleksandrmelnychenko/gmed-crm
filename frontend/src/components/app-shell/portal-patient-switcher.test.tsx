import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import type { PortalPatient } from "@/lib/portal-patient-context";
import {
  PortalPatientSwitcherBanner,
  PortalSidebarPatientSwitcher,
  portalPatientRoleLabel,
} from "./portal-patient-switcher";

const familyPatients: PortalPatient[] = [
  { id: "mother", name: "Synthetic Mother", patient_number: "P-1", access_kind: "self" },
  { id: "child", name: "Synthetic Child", patient_number: "P-2", access_kind: "guardian" },
];

describe("portalPatientRoleLabel", () => {
  it("distinguishes own profile from child/guardian profile in RU and DE", () => {
    expect(portalPatientRoleLabel({ access_kind: "self" }, "ru")).toBe("Мой профиль");
    expect(portalPatientRoleLabel({ access_kind: "guardian" }, "ru")).toBe("Ребёнок / подопечный");
    expect(portalPatientRoleLabel({ access_kind: "self" }, "de")).toBe("Mein Profil");
    expect(portalPatientRoleLabel({ access_kind: "guardian" }, "de")).toBe("Kind / Vertretung");
  });
});

describe("PortalPatientSwitcherBanner", () => {
  it("renders visible 1-click profile cards for both parent and child alongside the accessible #portal-patient combobox", () => {
    const html = renderToStaticMarkup(
      <PortalPatientSwitcherBanner
        patients={familyPatients}
        selectedPatientId="mother"
        lang="ru"
        onSelect={() => {}}
      />,
    );

    expect(html).toContain('data-testid="portal-patient-switcher"');
    expect(html).toContain("Переключить кабинет: вы или ребёнок");
    expect(html).toContain('for="portal-patient"');
    expect(html).toContain("Пациент");
    expect(html).toContain('id="portal-patient"');
    expect(html).toContain('data-testid="portal-patient-card-mother"');
    expect(html).toContain('data-testid="portal-patient-card-child"');
    expect(html).toContain("Synthetic Mother");
    expect(html).toContain("Мой профиль");
    expect(html).toContain("Synthetic Child");
    expect(html).toContain("Ребёнок / подопечный");
    expect(html).toContain("Открыть");
  });

  it("uses German copy when lang is de", () => {
    const html = renderToStaticMarkup(
      <PortalPatientSwitcherBanner
        patients={familyPatients}
        selectedPatientId="child"
        lang="de"
        onSelect={() => {}}
      />,
    );

    expect(html).toContain("Profil wechseln: Sie oder Ihr Kind");
    expect(html).toContain("Patient / Patientin");
    expect(html).toContain("Kind / Vertretung");
    expect(html).toContain("Öffnen");
  });
});

describe("PortalSidebarPatientSwitcher", () => {
  it("renders compact profile buttons in the sidebar when multiple profiles exist", () => {
    const html = renderToStaticMarkup(
      <PortalSidebarPatientSwitcher
        patients={familyPatients}
        selectedPatientId="mother"
        lang="ru"
        collapsed={false}
        onSelect={() => {}}
      />,
    );

    expect(html).toContain('data-testid="portal-sidebar-patient-switcher"');
    expect(html).toContain("Synthetic Mother");
    expect(html).toContain("Synthetic Child");
    expect(html).toContain("Ребёнок / подопечный");
    expect(html).not.toContain("Чат");
  });

  it("renders a single quick-switch button when sidebar is collapsed and hides when only one profile exists", () => {
    const collapsedHtml = renderToStaticMarkup(
      <PortalSidebarPatientSwitcher
        patients={familyPatients}
        selectedPatientId="mother"
        lang="ru"
        collapsed={true}
        onSelect={() => {}}
      />,
    );
    expect(collapsedHtml).toContain("Переключиться на: Synthetic Child");

    const singleHtml = renderToStaticMarkup(
      <PortalSidebarPatientSwitcher
        patients={[familyPatients[0]]}
        selectedPatientId="mother"
        lang="ru"
        collapsed={false}
        onSelect={() => {}}
      />,
    );
    expect(singleHtml).toBe("");
  });
});
